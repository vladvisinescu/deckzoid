use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket};
use std::sync::{Arc, OnceLock};
use std::thread;

use axum::extract::{Path, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use qrcode::QrCode;
use serde::Serialize;
use tokio::sync::oneshot;

use crate::library::Library;
use crate::player::{Player, TrackId};

pub(crate) struct PhoneRemote {
    pub(crate) qr: QrCode,
    _stop: oneshot::Sender<()>,
}

#[derive(Clone)]
struct Session {
    player: Player,
    library: Arc<OnceLock<Arc<Library>>>,
    host: HeaderValue,
    authorization: HeaderValue,
}

impl PhoneRemote {
    pub(crate) fn start(player: Player, library: Arc<OnceLock<Arc<Library>>>) -> io::Result<Self> {
        let listener = TcpListener::bind(SocketAddrV4::new(lan_address()?, 0))?;
        listener.set_nonblocking(true)?;
        let host = listener.local_addr()?.to_string();
        let token = format!("{:032x}", rand::random::<u128>());
        let qr = QrCode::new(format!("http://{host}/#{token}")).map_err(io::Error::other)?;
        let session = Session {
            player,
            library,
            host: HeaderValue::from_str(&host).expect("socket addresses are valid header values"),
            authorization: HeaderValue::from_str(&format!("Bearer {token}"))
                .expect("hex tokens are valid header values"),
        };

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()?;
        let listener = {
            let _guard = runtime.enter();
            tokio::net::TcpListener::from_std(listener)?
        };
        let (stop, closed) = oneshot::channel();
        thread::Builder::new()
            .name("deckzoid-phone-remote".into())
            .spawn(move || {
                runtime.block_on(async {
                    // Dropping the runtime also closes existing browser connections.
                    tokio::select! {
                        _ = closed => {},
                        result = axum::serve(listener, routes(session)) => {
                            if let Err(error) = result {
                                eprintln!("deckzoid: phone remote stopped: {error}");
                            }
                        }
                    }
                });
            })?;
        Ok(Self { qr, _stop: stop })
    }
}

fn lan_address() -> io::Result<Ipv4Addr> {
    let interfaces = if_addrs::get_if_addrs()?;
    let route_address = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| {
            // Connecting a UDP socket selects a route without transmitting a packet.
            socket.connect((Ipv4Addr::new(1, 1, 1, 1), 53))?;
            socket.local_addr()
        })
        .ok()
        .map(|address| address.ip());

    interfaces
        .into_iter()
        .filter_map(|interface| {
            let IpAddr::V4(address) = interface.ip() else {
                return None;
            };
            if !(address.is_private() || address.is_link_local()) {
                return None;
            }
            let priority = (
                !address.is_link_local(),
                cfg!(target_os = "linux") && interface.name.starts_with("wl"),
                route_address == Some(IpAddr::V4(address)),
            );
            Some((priority, address))
        })
        .max_by_key(|(priority, _)| *priority)
        .map(|(_, address)| address)
        .ok_or_else(|| {
            io::Error::other("No local IPv4 address found. Connect to Wi-Fi and try again.")
        })
}

fn routes(session: Session) -> Router {
    let api = Router::new()
        .route("/api/state", get(playback))
        .route("/api/transport/{action}", post(transport))
        .route("/api/volume/{volume}", post(volume))
        .route_layer(middleware::from_fn_with_state(session.clone(), authorize));

    Router::new()
        .route(
            "/",
            get(|| async { Html(include_str!("phone_remote/index.html")) }),
        )
        .route(
            "/remote.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("phone_remote/remote.css"),
                )
            }),
        )
        .route(
            "/remote.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("phone_remote/remote.js"),
                )
            }),
        )
        .route(
            "/wordmark.png",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/png")],
                    include_bytes!("../assets/deckzoid-wordmark.png").as_slice(),
                )
            }),
        )
        .route(
            "/geist-mono.ttf",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "font/ttf")],
                    include_bytes!("../assets/fonts/GeistMono-Regular.ttf").as_slice(),
                )
            }),
        )
        .merge(api)
        .layer(middleware::from_fn_with_state(session.clone(), local_host))
        .with_state(session)
}

async fn local_host(State(session): State<Session>, request: Request, next: Next) -> Response {
    if request.headers().get(header::HOST) != Some(&session.host) {
        return StatusCode::MISDIRECTED_REQUEST.into_response();
    }
    let mut response = next.run(request).await;
    response.headers_mut().extend([
        (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        (
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
        (
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'",
            ),
        ),
    ]);
    response
}

async fn authorize(State(session): State<Session>, request: Request, next: Next) -> Response {
    if request.headers().get(header::AUTHORIZATION) != Some(&session.authorization) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    next.run(request).await
}

#[derive(Serialize)]
struct RemoteTrack {
    title: String,
    artist: String,
    paused: bool,
    position: u64,
    duration: Option<u64>,
    can_previous: bool,
    can_next: bool,
}

#[derive(Serialize)]
struct RemoteAlbum<'a> {
    id: usize,
    title: &'a str,
    current: usize,
    first: usize,
    titles: Vec<&'a str>,
}

impl<'a> RemoteAlbum<'a> {
    fn for_track(library: &'a Library, id: TrackId) -> Option<Self> {
        const NEARBY_TRACKS: usize = 6;
        let album = library.albums.get(id.album)?;
        let first = id.track.saturating_sub(NEARBY_TRACKS);
        let end = id
            .track
            .saturating_add(NEARBY_TRACKS + 1)
            .min(album.tracks.len());
        Some(Self {
            id: id.album,
            title: &album.title,
            current: id.track,
            first,
            titles: album
                .tracks
                .get(first..end)?
                .iter()
                .map(|track| track.title.as_str())
                .collect(),
        })
    }
}

#[derive(Serialize)]
struct RemotePlayback<'a> {
    track: Option<RemoteTrack>,
    album: Option<RemoteAlbum<'a>>,
    volume: u8,
}

async fn playback(State(session): State<Session>) -> Response {
    let playback = session.player.snapshot();
    let album = session
        .library
        .get()
        .zip(playback.playing.as_ref())
        .and_then(|(library, track)| RemoteAlbum::for_track(library, track.id));
    Json(RemotePlayback {
        volume: playback.volume,
        album,
        track: playback.playing.as_ref().map(|track| RemoteTrack {
            title: track.title.to_string(),
            artist: track.artist.to_string(),
            paused: track.paused,
            position: track.position.as_secs(),
            duration: track.duration.map(|duration| duration.as_secs()),
            can_previous: track.slot > 0,
            can_next: playback.next_track().is_some(),
        }),
    })
    .into_response()
}

async fn transport(State(session): State<Session>, Path(action): Path<String>) -> StatusCode {
    match action.as_str() {
        "previous" => session.player.step(-1),
        "toggle" => session.player.toggle_pause(),
        "next" => session.player.step(1),
        _ => return StatusCode::NOT_FOUND,
    }
    StatusCode::NO_CONTENT
}

async fn volume(State(session): State<Session>, Path(volume): Path<u8>) -> StatusCode {
    if volume > 100 {
        return StatusCode::BAD_REQUEST;
    }
    session.player.set_volume(volume);
    StatusCode::NO_CONTENT
}
