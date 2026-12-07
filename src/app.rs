use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    self, Align, Button, Color32, FontId, Frame, Key, Label, Layout, ProgressBar, Rect, Response,
    RichText, ScrollArea, Sense, SidePanel, Stroke, StrokeKind, Vec2, WidgetInfo, WidgetType, vec2,
};
use gilrs::{Button as PadButton, EventType, Gilrs};

use crate::artwork::Artwork;
use crate::library::Library;
use crate::player::{Playback, Player, QueueMode, TrackId};

mod now_playing;
use now_playing::NowPlaying;

const ACCENT: Color32 = Color32::from_rgb(255, 188, 121);
const BACKGROUND: Color32 = Color32::from_rgb(16, 17, 19);
const SURFACE: Color32 = Color32::from_rgb(23, 25, 28);
const BORDER: Color32 = Color32::from_rgb(56, 59, 64);
const INFO: Color32 = Color32::from_rgb(183, 186, 187);
const PIXEL_FONT: &str = "Geist Pixel Square";
const SANS_FONT: &str = "Geist Sans";
const MAX_COLUMNS: usize = 5;
const MIN_ALBUM_WIDTH: f32 = 194.0;
const PANEL_MARGIN: i8 = 16;
const PLAYER_MARGIN: i8 = 12;

pub(crate) struct Deckzoid {
    wordmark: egui::TextureHandle,
    library: Load,
    screens: Vec<Screen>,
    scroll_to_focus: bool,
    cover_focus: Option<usize>,
    scroll_to_cover: bool,
    artwork: Artwork,
    now_playing: NowPlaying,
    gamepads: Option<Gilrs>,
    player: Player,
}

enum Load {
    Scanning(Receiver<io::Result<Library>>),
    Ready(Library),
    Problem(String),
}

#[derive(Clone, Copy)]
enum Input {
    Up,
    Down,
    Left,
    Right,
    Open,
    Back,
    Pause,
    Previous,
    Next,
    Queue,
    Browse,
    PlayScope,
    Shuffle,
    CoverFocus,
}

#[derive(Clone, Copy)]
enum Screen {
    Albums {
        artist: Option<usize>,
        focus: usize,
    },
    Artists {
        focus: usize,
    },
    Tracks {
        album: usize,
        artist: Option<usize>,
        focus: usize,
    },
    Queue {
        focus: usize,
    },
    NowPlaying,
}

impl Screen {
    fn next_view(self) -> (Self, &'static str) {
        match self {
            Self::Albums { .. } => (Self::Artists { focus: 0 }, "Artists"),
            Self::Artists { .. } => (Self::NowPlaying, "Now Playing"),
            Self::NowPlaying => (
                Self::Albums {
                    artist: None,
                    focus: 0,
                },
                "Albums",
            ),
            Self::Tracks { .. } | Self::Queue { .. } => unreachable!("only root screens cycle"),
        }
    }

    fn playback_scope(self) -> Option<PlaybackScope> {
        match self {
            Self::Albums {
                artist: Some(artist),
                ..
            }
            | Self::Tracks {
                artist: Some(artist),
                ..
            }
            | Self::Artists { focus: artist } => Some(PlaybackScope::Artist(artist)),
            Self::Albums { focus: album, .. } | Self::Tracks { album, .. } => {
                Some(PlaybackScope::Album(album))
            }
            Self::Queue { .. } | Self::NowPlaying => None,
        }
    }

    fn focus_mut(&mut self) -> Option<&mut usize> {
        match self {
            Self::Albums { focus, .. }
            | Self::Artists { focus }
            | Self::Tracks { focus, .. }
            | Self::Queue { focus } => Some(focus),
            Self::NowPlaying => None,
        }
    }
}

#[derive(Clone, Copy)]
enum PlaybackScope {
    Album(usize),
    Artist(usize),
}

impl Deckzoid {
    pub(crate) fn new(context: &egui::Context, root: PathBuf) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BACKGROUND;
        visuals.override_text_color = Some(Color32::from_rgb(242, 241, 238));
        visuals.selection.stroke.color = ACCENT;
        context.set_visuals(visuals);
        let mut fonts = egui::FontDefinitions::default();
        let geist_mono = "Geist Mono".to_owned();
        fonts.font_data.insert(
            geist_mono.clone(),
            egui::FontData::from_static(include_bytes!("../assets/fonts/GeistMono-Regular.ttf"))
                .into(),
        );
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, geist_mono);
        fonts.font_data.insert(
            PIXEL_FONT.into(),
            egui::FontData::from_static(include_bytes!("../assets/fonts/GeistPixel-Square.ttf"))
                .into(),
        );
        let mut pixel_fonts = fonts.families[&egui::FontFamily::Monospace].clone();
        pixel_fonts.insert(0, PIXEL_FONT.into());
        fonts
            .families
            .insert(egui::FontFamily::Name(PIXEL_FONT.into()), pixel_fonts);
        fonts.font_data.insert(
            SANS_FONT.into(),
            egui::FontData::from_static(include_bytes!("../assets/fonts/Geist-Regular.ttf")).into(),
        );
        let mut sans_fonts = fonts.families[&egui::FontFamily::Proportional].clone();
        sans_fonts.insert(0, SANS_FONT.into());
        fonts
            .families
            .insert(egui::FontFamily::Name(SANS_FONT.into()), sans_fonts);
        context.set_fonts(fonts);
        let wordmark = image::load_from_memory(include_bytes!("../assets/deckzoid-wordmark.png"))
            .expect("the bundled Deckzoid wordmark is a valid PNG")
            .into_rgba8();
        let wordmark = context.load_texture(
            "Deckzoid wordmark",
            egui::ColorImage::from_rgba_unmultiplied(
                [wordmark.width() as usize, wordmark.height() as usize],
                wordmark.as_raw(),
            ),
            egui::TextureOptions::LINEAR,
        );
        let (send, receive) = mpsc::channel();
        let wake = context.clone();
        thread::spawn(move || {
            let _ = send.send(Library::scan(&root));
            wake.request_repaint();
        });
        Self {
            wordmark,
            library: Load::Scanning(receive),
            screens: vec![Screen::Albums {
                artist: None,
                focus: 0,
            }],
            scroll_to_focus: false,
            cover_focus: None,
            scroll_to_cover: false,
            artwork: Artwork::new(context.clone()),
            now_playing: NowPlaying::default(),
            gamepads: Gilrs::new().ok(),
            player: Player::new(),
        }
    }

    fn columns(width: f32) -> usize {
        (width / MIN_ALBUM_WIDTH)
            .floor()
            .clamp(1.0, MAX_COLUMNS as f32) as usize
    }

    fn screen(&self) -> Screen {
        *self
            .screens
            .last()
            .expect("the library always has a root screen")
    }

    fn push(&mut self, screen: Screen) {
        self.screens.push(screen);
        self.scroll_to_focus = true;
    }

    fn back(&mut self) {
        if self.cover_focus.take().is_some() {
            return;
        }
        if self.screens.len() > 1 {
            self.screens.pop();
            self.scroll_to_focus = true;
        }
    }

    fn input(&mut self, input: Input, columns: usize, playback: &Playback) {
        let screen = self.screen();
        match input {
            Input::Pause => {
                if playback.playing.is_some() {
                    self.player.toggle_pause();
                } else {
                    self.play_focused_track();
                }
            }
            Input::Previous => self.player.step(-1),
            Input::Next => self.player.step(1),
            Input::Back => self.back(),
            Input::Queue => {
                self.cover_focus = None;
                if matches!(screen, Screen::Queue { .. }) {
                    self.back();
                } else {
                    self.push(Screen::Queue {
                        focus: playback.playing.as_ref().map_or(0, |track| track.slot),
                    });
                }
            }
            Input::Browse => {
                self.cover_focus = None;
                let (root, _) = self.screens[0].next_view();
                self.screens = vec![root];
                self.scroll_to_focus = true;
            }
            Input::PlayScope | Input::Shuffle => {
                let scope = screen
                    .playback_scope()
                    .or_else(|| self.artist_in_view().map(PlaybackScope::Artist));
                if let Some(scope) = scope {
                    self.play(scope, None, matches!(input, Input::Shuffle));
                }
            }
            Input::CoverFocus => self.toggle_cover_focus(playback),
            action if self.cover_focus.is_some() => self.input_covers(action, columns),
            action => {
                let Load::Ready(library) = &self.library else {
                    return;
                };
                let (count, columns) = match screen {
                    Screen::Albums { artist, .. } => (
                        match artist {
                            Some(artist) => library.artists[artist].albums.len(),
                            None => library.albums.len(),
                        },
                        columns,
                    ),
                    Screen::Artists { .. } => (library.artists.len(), 1),
                    Screen::Tracks { album, .. } => (library.albums[album].tracks.len(), 1),
                    Screen::Queue { .. } => (playback.queue.len(), 1),
                    Screen::NowPlaying => return,
                };
                if count == 0 {
                    return;
                }
                let Some(focus) = self.screens.last_mut().and_then(Screen::focus_mut) else {
                    return;
                };
                if matches!(action, Input::Open) {
                    let index = (*focus).min(count - 1);
                    self.activate(index);
                } else if let Some(next) = move_focus(action, *focus, columns, count) {
                    *focus = next;
                    self.scroll_to_focus = true;
                }
            }
        }
    }

    fn activate(&mut self, index: usize) {
        let Load::Ready(library) = &self.library else {
            return;
        };
        self.cover_focus = None;
        let Some(focus) = self.screens.last_mut().and_then(Screen::focus_mut) else {
            return;
        };
        *focus = index;
        match self.screen() {
            Screen::Albums { artist, .. } => {
                let album = artist.map_or(index, |artist| library.artists[artist].albums[index]);
                self.push(Screen::Tracks {
                    album,
                    artist,
                    focus: 0,
                });
                if artist.is_none() {
                    self.play(PlaybackScope::Album(album), None, false);
                }
            }
            Screen::Artists { .. } => self.push(Screen::Albums {
                artist: Some(index),
                focus: 0,
            }),
            Screen::Tracks { .. } => self.play_focused_track(),
            Screen::Queue { .. } => self.player.jump(index),
            Screen::NowPlaying => {}
        }
    }

    fn play_focused_track(&self) {
        let screen = self.screen();
        if let Screen::Tracks { album, focus, .. } = screen
            && let Some(scope) = screen.playback_scope()
        {
            self.play(
                scope,
                Some(TrackId {
                    album,
                    track: focus,
                }),
                false,
            );
        }
    }

    fn play(&self, scope: PlaybackScope, start: Option<TrackId>, shuffled: bool) {
        let Load::Ready(library) = &self.library else {
            return;
        };
        let (albums, mode) = match &scope {
            PlaybackScope::Album(album) => (
                std::slice::from_ref(album),
                if shuffled {
                    QueueMode::ShuffledAlbum
                } else {
                    QueueMode::Album
                },
            ),
            PlaybackScope::Artist(artist) => {
                let Some(artist) = library.artists.get(*artist) else {
                    return;
                };
                (
                    artist.albums.as_slice(),
                    if shuffled {
                        QueueMode::ShuffledArtist
                    } else {
                        QueueMode::Artist
                    },
                )
            }
        };
        let tracks: Vec<_> = albums
            .iter()
            .filter_map(|&album| library.albums.get(album).map(|details| (album, details)))
            .flat_map(|(album, details)| {
                details
                    .tracks
                    .iter()
                    .enumerate()
                    .map(move |(track, item)| (TrackId { album, track }, item.path.clone()))
            })
            .collect();
        let start = if let Some(start) = start {
            let Some(index) = tracks.iter().position(|(id, _)| *id == start) else {
                return;
            };
            index
        } else {
            0
        };
        self.player.play(tracks, mode, start);
    }

    fn artist_in_view(&self) -> Option<usize> {
        self.screens
            .iter()
            .rev()
            .find_map(|screen| match screen.playback_scope()? {
                PlaybackScope::Artist(artist) => Some(artist),
                PlaybackScope::Album(_) => None,
            })
    }

    fn toggle_cover_focus(&mut self, playback: &Playback) {
        if self.cover_focus.take().is_some() {
            return;
        }
        let Load::Ready(library) = &self.library else {
            return;
        };
        let Some(artist) = self
            .artist_in_view()
            .and_then(|index| library.artists.get(index))
        else {
            return;
        };
        let active_album = playback.playing.as_ref().map(|playing| playing.id.album);
        self.cover_focus = Some(
            artist
                .albums
                .iter()
                .position(|album| Some(*album) == active_album)
                .unwrap_or(0),
        );
        self.scroll_to_cover = true;
    }

    fn input_covers(&mut self, input: Input, columns: usize) {
        let Load::Ready(library) = &self.library else {
            return;
        };
        let Some(artist) = self.artist_in_view() else {
            return;
        };
        let Some(focus) = self.cover_focus else {
            return;
        };
        let albums = &library.artists[artist].albums;
        if matches!(input, Input::Open) {
            self.play(
                PlaybackScope::Artist(artist),
                Some(TrackId {
                    album: albums[focus],
                    track: 0,
                }),
                false,
            );
        } else if let Some(next) = move_focus(input, focus, columns, albums.len()) {
            self.cover_focus = Some(next);
            self.scroll_to_cover = true;
        }
    }

    fn render_album_actions(&self, ui: &mut egui::Ui, album: usize) {
        let scope = PlaybackScope::Album(album);
        if ui
            .add(music_button(
                MusicIcon::Play,
                pixel("[R2] Play album"),
                None,
            ))
            .clicked()
        {
            self.play(scope, None, false);
        }
        if ui
            .add(music_button(
                MusicIcon::Shuffle,
                pixel("[Menu] Shuffle album"),
                None,
            ))
            .clicked()
        {
            self.play(scope, None, true);
        }
    }

    fn poll(
        &mut self,
        context: &egui::Context,
        columns: usize,
        cover_columns: usize,
        playback: &Playback,
    ) {
        if let Load::Scanning(receiver) = &self.library {
            match receiver.try_recv() {
                Ok(Ok(library)) => self.library = Load::Ready(library),
                Ok(Err(error)) => self.library = Load::Problem(error.to_string()),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.library = Load::Problem("The scanner stopped before finishing.".into());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        let focused = context.input(|state| state.viewport().focused.unwrap_or(true));
        let mut actions = Vec::new();
        if let Some(gamepads) = &mut self.gamepads {
            while let Some(event) = gamepads.next_event() {
                if !focused {
                    continue;
                }
                let direction = |button| match button {
                    PadButton::DPadUp => Some(Input::Up),
                    PadButton::DPadDown => Some(Input::Down),
                    PadButton::DPadLeft => Some(Input::Left),
                    PadButton::DPadRight => Some(Input::Right),
                    _ => None,
                };
                let action = match event.event {
                    EventType::ButtonPressed(button, _) => direction(button).or(match button {
                        PadButton::South => Some(Input::Open),
                        PadButton::East => Some(Input::Back),
                        PadButton::West => Some(Input::Pause),
                        PadButton::North => Some(Input::Queue),
                        PadButton::Select => Some(Input::Browse),
                        PadButton::Start => Some(Input::Shuffle),
                        PadButton::RightTrigger2 => Some(Input::PlayScope),
                        PadButton::LeftTrigger2 => Some(Input::CoverFocus),
                        PadButton::LeftTrigger => Some(Input::Previous),
                        PadButton::RightTrigger => Some(Input::Next),
                        _ => None,
                    }),
                    _ => None,
                };
                actions.extend(action);
            }
        }

        if focused {
            context.input_mut(|state| {
                for (key, action) in [
                    (Key::ArrowUp, Input::Up),
                    (Key::ArrowDown, Input::Down),
                    (Key::ArrowLeft, Input::Left),
                    (Key::ArrowRight, Input::Right),
                    (Key::Enter, Input::Open),
                    (Key::Escape, Input::Back),
                    (Key::Space, Input::Pause),
                    (Key::Y, Input::Queue),
                    (Key::Tab, Input::Browse),
                    (Key::S, Input::Shuffle),
                    (Key::P, Input::PlayScope),
                    (Key::C, Input::CoverFocus),
                    (Key::Q, Input::Previous),
                    (Key::E, Input::Next),
                ] {
                    if state.consume_key(egui::Modifiers::NONE, key) {
                        actions.push(action);
                    }
                }
            });
        }
        if !actions.is_empty() {
            // Navigation uses the screen selection for both keyboard and controller input.
            context.memory_mut(|memory| {
                memory.move_focus(egui::FocusDirection::None);
                if let Some(id) = memory.focused() {
                    memory.surrender_focus(id);
                }
            });
        }
        for action in actions {
            let columns = if self.cover_focus.is_some() {
                cover_columns
            } else {
                columns
            };
            self.input(action, columns, playback);
        }
        context.request_repaint_after(Duration::from_millis(if focused { 33 } else { 350 }));
    }

    fn render_library(&mut self, ui: &mut egui::Ui, columns: usize, playback: &Playback) {
        let Load::Ready(library) = &self.library else {
            match &self.library {
                Load::Scanning(_) => ui.label("Scanning your music folder…"),
                Load::Problem(error) => ui.label(format!("Could not open music folder: {error}")),
                Load::Ready(_) => unreachable!(),
            };
            return;
        };
        if library.albums.is_empty() {
            ui.label("No supported tracks in this folder. Mount your music card or launch with --music DIRECTORY.");
            return;
        }

        let screen = self.screen();
        let scroll = self.scroll_to_focus;
        let selected = match screen {
            Screen::Albums { artist, focus } => {
                let filtered = artist.map(|index| &library.artists[index]);
                if let Some(artist) = filtered {
                    ui.add(Label::new(sans(&artist.name).heading()).truncate());
                } else {
                    ui.heading(sans("Albums"));
                }
                ui.horizontal_wrapped(|ui| {
                    let stats = if let Some(artist) = filtered {
                        format!(
                            "{}  /  {}",
                            count_label(artist.albums.len(), "ALBUM", "ALBUMS"),
                            count_label(artist.track_count, "TRACK", "TRACKS")
                        )
                    } else {
                        format!(
                            "{} ALBUMS  /  {} TRACKS",
                            library.albums.len(),
                            library.track_count()
                        )
                    };
                    ui.label(mono(stats).color(INFO));
                    if artist.is_none() {
                        self.render_album_actions(ui, focus);
                    }
                });
                if artist.is_none() && library.unreadable_entries > 0 {
                    ui.label(format!(
                        "{} entries could not be read.",
                        library.unreadable_entries
                    ));
                }
                let count = filtered.map_or(library.albums.len(), |artist| artist.albums.len());
                let choice = |index: usize| {
                    let album =
                        &library.albums[filtered.map_or(index, |artist| artist.albums[index])];
                    Choice {
                        title: album.title.clone(),
                        byline: if artist.is_none() {
                            album.artist.clone()
                        } else {
                            String::new()
                        },
                        detail: count_label(album.tracks.len(), "track", "tracks"),
                        ..Choice::default()
                    }
                };
                render_choices(
                    ui,
                    ("albums", artist),
                    count,
                    ChoiceLayout::Albums(columns),
                    focus,
                    scroll,
                    choice,
                )
            }
            Screen::Artists { focus } => {
                ui.heading(sans("Artists"));
                ui.label(mono(count_label(library.artists.len(), "ARTIST", "ARTISTS")).color(INFO));
                render_choices(
                    ui,
                    "artists",
                    library.artists.len(),
                    ChoiceLayout::Rows,
                    focus,
                    scroll,
                    |index| {
                        let artist = &library.artists[index];
                        Choice {
                            title: artist.name.clone(),
                            title_font: Some(sans_font(13.0)),
                            detail: format!(
                                "{}  ·  {}",
                                count_label(artist.track_count, "track", "tracks"),
                                count_label(artist.albums.len(), "album", "albums")
                            ),
                            ..Choice::default()
                        }
                    },
                )
            }
            Screen::Tracks {
                album,
                artist,
                focus,
            } => {
                let details = &library.albums[album];
                ui.heading(sans(&details.title));
                ui.horizontal_wrapped(|ui| {
                    if artist.is_none() {
                        self.render_album_actions(ui, album);
                    }
                    ui.add(Label::new(sans(&details.artist).color(INFO)).truncate());
                });
                render_choices(
                    ui,
                    ("tracks", album),
                    details.tracks.len(),
                    ChoiceLayout::Rows,
                    focus,
                    scroll,
                    |index| {
                        Choice::line(format!("{:02}  {}", index + 1, details.tracks[index].title))
                    },
                )
            }
            Screen::NowPlaying => {
                let playing = playback.playing.as_ref();
                let cover = playing.and_then(|track| {
                    let album = track.id.album;
                    self.artwork.texture(album, &library.albums[album])
                });
                self.now_playing.render(ui, library, playing, cover);
                None
            }
            Screen::Queue { focus } => {
                ui.heading(sans("Queue"));
                if let Some(mode) = playback.mode {
                    let label = match mode {
                        QueueMode::Album => "ALBUM ORDER",
                        QueueMode::ShuffledAlbum => "SHUFFLED ALBUM",
                        QueueMode::Artist => "ARTIST ORDER",
                        QueueMode::ShuffledArtist => "SHUFFLED ARTIST",
                    };
                    ui.label(mono(label).color(INFO));
                } else {
                    ui.label("Play some music to fill the queue.");
                }
                let choice = |slot: usize| {
                    let id = playback.queue[slot];
                    let track = &library.albums[id.album].tracks[id.track];
                    let marker = if playback
                        .playing
                        .as_ref()
                        .is_some_and(|track| track.slot == slot)
                    {
                        "NOW  "
                    } else {
                        ""
                    };
                    Choice {
                        title: format!("{:02}  {marker}{}", slot + 1, track.title),
                        byline: track.artist.clone(),
                        ..Choice::default()
                    }
                };
                render_choices(
                    ui,
                    "queue",
                    playback.queue.len(),
                    ChoiceLayout::Rows,
                    focus.min(playback.queue.len().saturating_sub(1)),
                    scroll,
                    choice,
                )
            }
        };
        self.scroll_to_focus = false;
        if let Some(index) = selected {
            self.activate(index);
        }
    }

    fn render_player(&mut self, ui: &mut egui::Ui, playback: &Playback, cover_columns: usize) {
        let artist = self.artist_in_view();
        ui.horizontal_wrapped(|ui| {
            ui.label(mono("NOW PLAYING").size(12.0).color(ACCENT));
            let artist_mode = playback.mode.map_or(artist.is_some(), |mode| {
                matches!(mode, QueueMode::Artist | QueueMode::ShuffledArtist)
            });
            let mode = if artist_mode {
                "ARTIST MODE"
            } else {
                "ALBUM MODE"
            };
            ui.label(mono(mode).size(10.0).color(INFO));
        });
        ui.separator();
        ui.add_space(4.0);

        let playing = playback.playing.as_ref();
        if let Some(item) = playing
            && let Load::Ready(library) = &self.library
        {
            let album = &library.albums[item.id.album];
            let track = &album.tracks[item.id.track];
            ui.add(Label::new(RichText::new(&track.title).size(18.0).strong()).truncate());
            ui.add(Label::new(sans(&track.artist).size(11.0).color(INFO)).truncate());
            ui.add(Label::new(mono(&album.title).size(11.0).color(INFO)).truncate());
            ui.add_space(4.0);
            let elapsed = item.position;
            if let Some(total) = item.duration.filter(|duration| !duration.is_zero()) {
                ui.add(progress_bar(elapsed.div_duration_f32(total)));
                ui.horizontal(|ui| {
                    ui.label(mono(time(elapsed)).size(10.0).color(INFO));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(mono(time(total)).size(10.0).color(INFO));
                    });
                });
            } else {
                ui.label(mono(time(elapsed)).color(INFO));
            }
            self.render_up_next(ui, playback);
        } else {
            ui.label("Nothing playing");
        }
        if let Some(error) = &playback.error {
            ui.label(mono(error).color(ACCENT));
        }

        ui.add_space(4.0);
        self.render_transport(ui, playback);

        if let Some(artist) = artist {
            self.render_covers(ui, artist, playback, cover_columns);
        }
    }

    fn render_up_next(&self, ui: &mut egui::Ui, playback: &Playback) {
        let Some(next) = playback.next_track() else {
            return;
        };
        let Load::Ready(library) = &self.library else {
            return;
        };
        let track = &library.albums[next.album].tracks[next.track];
        let bounds = ui.available_rect_before_wrap();
        if bounds.width() < 84.0 {
            return;
        }
        ui.horizontal_top(|ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(bounds));
            ui.label(pixel("UP NEXT").size(11.0).color(ACCENT.gamma_multiply(0.72)));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let title = pixel(track.title.as_str()).size(11.0).color(INFO);
                let artist = pixel(track.artist.as_str())
                    .size(10.0)
                    .color(INFO.gamma_multiply(0.76));
                ui.add(Label::new(title).truncate()).on_hover_text(&track.title);
                ui.add(Label::new(artist).truncate()).on_hover_text(&track.artist);
            });
        });
    }

    fn render_transport(&mut self, ui: &mut egui::Ui, playback: &Playback) {
        let playing = playback.playing.as_ref();
        ui.horizontal_wrapped(|ui| {
            let previous = playing.is_some_and(|track| track.slot > 0);
            let next = playback.next_track().is_some();
            let (icon, action) = match playing {
                Some(track) if track.paused => (MusicIcon::Play, "X Resume"),
                Some(_) => (MusicIcon::Pause, "X Pause"),
                None => (MusicIcon::Play, "X Play"),
            };
            let play = playing.is_some() || matches!(self.screen(), Screen::Tracks { .. });
            if ui
                .add_enabled(
                    previous,
                    music_button(MusicIcon::Previous, pixel("L1 Prev").size(13.0), None),
                )
                .clicked()
            {
                self.player.step(-1);
            }
            if ui
                .add_enabled(play, music_button(icon, pixel(action).size(13.0), None))
                .clicked()
            {
                self.input(Input::Pause, 1, playback);
            }
            if ui
                .add_enabled(
                    next,
                    music_button(MusicIcon::Next, pixel("R1 Next").size(13.0), None),
                )
                .clicked()
            {
                self.player.step(1);
            }
        });
    }

    fn render_now_playing_controls(&mut self, ui: &mut egui::Ui, playback: &Playback) {
        let playing = playback.playing.as_ref();
        let elapsed = playing.map_or(Duration::ZERO, |track| track.position);
        let total = playing
            .and_then(|track| track.duration)
            .filter(|duration| !duration.is_zero());
        let progress = total.map_or(0.0, |total| elapsed.div_duration_f32(total));
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.scope(|ui| {
            ui.visuals_mut().extreme_bg_color = BORDER;
            ui.add(progress_bar(progress));
        });

        Frame::new()
            .inner_margin(egui::Margin::symmetric(PANEL_MARGIN, 6))
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.set_min_height(28.0);
                    self.render_transport(ui, playback);
                    if playing.is_some() {
                        ui.add_space(8.0);
                        let timestamp = total.map_or_else(
                            || time(elapsed),
                            |total| format!("{} / {}", time(elapsed), time(total)),
                        );
                        ui.label(mono(timestamp).size(12.0).color(INFO));
                        ui.add_space(8.0);
                        self.render_up_next(ui, playback);
                    }
                });
            });
    }

    fn render_covers(
        &mut self,
        ui: &mut egui::Ui,
        artist: usize,
        playback: &Playback,
        columns: usize,
    ) {
        let Load::Ready(library) = &self.library else {
            return;
        };
        let Some(details) = library.artists.get(artist) else {
            return;
        };
        ui.add_space(8.0);
        ui.separator();
        ui.add(Label::new(sans(&details.name).strong()).truncate());
        ui.horizontal_wrapped(|ui| {
            let play = music_button(
                MusicIcon::Play,
                pixel("R2 Play artist").size(13.0),
                Some(Stroke::new(1.0_f32, ACCENT)),
            );
            if ui.add(play).clicked() {
                self.play(PlaybackScope::Artist(artist), None, false);
            }
            if ui
                .add(music_button(
                    MusicIcon::Shuffle,
                    pixel("Menu Shuffle").size(13.0),
                    None,
                ))
                .on_hover_text("Shuffle artist")
                .clicked()
            {
                self.play(PlaybackScope::Artist(artist), None, true);
            }
        });
        ui.add_space(4.0);
        let cover_focus = self.cover_focus;
        let mut toggle_focus = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Album covers").strong());
            let hint = if cover_focus.is_some() {
                "Library"
            } else {
                "Focus covers"
            };
            toggle_focus = ui
                .add(hinted_button("L2", hint).min_size(vec2(0.0, 20.0)))
                .clicked();
        });
        let playing_album = playback.playing.as_ref().map(|track| track.id.album);
        let mut selected_album = None;
        let spacing = vec2(8.0, 7.0);
        let image_size = ((ui.available_width() - 10.0 - spacing.x * (columns - 1) as f32)
            / columns as f32)
            .floor()
            .max(1.0);
        let height = image_size + 22.0;
        ui.add_space(6.0);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = spacing;
            let size = vec2(image_size, height);
            for (row, albums) in details.albums.chunks(columns).enumerate() {
                ui.horizontal(|ui| {
                    for (column, &album) in albums.iter().enumerate() {
                        let index = row * columns + column;
                        let entry = &library.albums[album];
                        let bounds = Rect::from_min_size(ui.next_widget_position(), size);
                        let texture = if ui.is_rect_visible(bounds) {
                            self.artwork.texture(album, entry)
                        } else {
                            None
                        };
                        let focused = Some(index) == cover_focus;
                        let response = cover_cell(
                            ui,
                            &entry.title,
                            texture,
                            size,
                            Some(album) == playing_album,
                            focused,
                        );
                        if focused && self.scroll_to_cover {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            selected_album = Some((index, album));
                        }
                    }
                });
            }
        });
        self.scroll_to_cover = false;
        if toggle_focus {
            self.toggle_cover_focus(playback);
        }
        if let Some((index, album)) = selected_album {
            self.cover_focus = Some(index);
            self.play(
                PlaybackScope::Artist(artist),
                Some(TrackId { album, track: 0 }),
                false,
            );
        }
    }
}

impl eframe::App for Deckzoid {
    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        let viewport_width = context.content_rect().width();
        let player_width = (viewport_width / 3.0).round();
        let panel_margins = f32::from(PANEL_MARGIN) * 2.0;
        let columns = Self::columns(viewport_width - player_width - panel_margins);
        let cover_columns = if player_width >= 360.0 { 3 } else { 2 };
        let playback = self.player.snapshot();
        self.poll(context, columns, cover_columns, &playback);
        self.artwork.poll(context);

        egui::TopBottomPanel::top("header")
            .frame(
                Frame::new()
                    .fill(SURFACE)
                    .inner_margin(egui::Margin::symmetric(PANEL_MARGIN, 8)),
            )
            .show(context, |ui| {
                ui.horizontal(|ui| {
                    let size = self.wordmark.size_vec2();
                    ui.add(
                        egui::Image::from_texture(&self.wordmark)
                            .fit_to_exact_size(size * (110.0 / size.x))
                            .tint(Color32::WHITE.gamma_multiply(0.78))
                            .alt_text("Deckzoid"),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let queue = if matches!(self.screen(), Screen::Queue { .. }) {
                            "Close queue"
                        } else {
                            "Queue"
                        };
                        if ui.add(hinted_button("Y", queue)).clicked() {
                            self.input(Input::Queue, columns, &playback);
                        }
                        let (_, view) = self.screens[0].next_view();
                        if ui.add(hinted_button("View", view)).clicked() {
                            self.input(Input::Browse, columns, &playback);
                        }
                        if (self.screens.len() > 1 || self.cover_focus.is_some())
                            && ui.add(hinted_button("B", "Back")).clicked()
                        {
                            self.back();
                        }
                    });
                });
            });

        let now_playing = matches!(self.screen(), Screen::NowPlaying);
        if !now_playing {
            self.now_playing.reset();
            SidePanel::right("player")
                .resizable(false)
                .exact_width(player_width)
                .frame(Frame::new().fill(SURFACE).inner_margin(PLAYER_MARGIN))
                .show(context, |ui| {
                    ScrollArea::vertical()
                        .id_salt(("player-content", self.artist_in_view()))
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.render_player(ui, &playback, cover_columns));
                });
        }

        let footer_margin = if now_playing {
            egui::Margin::ZERO
        } else {
            egui::Margin::symmetric(PANEL_MARGIN, 8)
        };
        egui::TopBottomPanel::bottom("library-controls")
            .show_separator_line(!now_playing)
            .frame(
                Frame::new()
                    .fill(SURFACE)
                    .inner_margin(footer_margin),
            )
            .show(context, |ui| {
                if now_playing {
                    self.render_now_playing_controls(ui, &playback);
                    return;
                }
                let action = if self.cover_focus.is_some() {
                    "Play this album"
                } else {
                    match self.screen() {
                        Screen::Tracks { .. } | Screen::Queue { .. } => "Play track",
                        Screen::Artists { .. } => "Open artist",
                        Screen::Albums { artist: Some(_), .. } => "Open album",
                        Screen::Albums { artist: None, .. } => "Play album",
                        Screen::NowPlaying => unreachable!("Now Playing has transport controls"),
                    }
                };
                let target = if self.cover_focus.is_some() {
                    "Covers"
                } else {
                    "Browse"
                };
                let back = if self.cover_focus.is_some() {
                    "    [L2] Library"
                } else {
                    ""
                };
                ui.label(pixel(format!("[D-pad] {target}    [A] {action}{back}")).color(INFO));
            });

        egui::CentralPanel::default()
            .frame(Frame::new().fill(BACKGROUND).inner_margin(PANEL_MARGIN))
            .show(context, |ui| self.render_library(ui, columns, &playback));
    }
}

enum ChoiceLayout {
    Albums(usize),
    Rows,
}

#[derive(Default)]
struct Choice {
    title: String,
    title_font: Option<FontId>,
    byline: String,
    detail: String,
}

impl Choice {
    fn line(title: String) -> Self {
        Self {
            title,
            ..Self::default()
        }
    }
}

fn render_choices(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    count: usize,
    layout: ChoiceLayout,
    focus: usize,
    scroll: bool,
    choice: impl Fn(usize) -> Choice,
) -> Option<usize> {
    let (columns, height, title_rows) = match layout {
        ChoiceLayout::Albums(columns) => (columns, 64.0, 2),
        ChoiceLayout::Rows => (1, 28.0, 1),
    };
    let spacing = vec2(8.0, 5.0);
    let mut selected = None;
    ui.add_space(6.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = spacing;
        ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, false])
            .show_rows(ui, height, count.div_ceil(columns), |ui, rows| {
                let width = ((ui.available_width() - 10.0 - spacing.x * (columns - 1) as f32)
                    / columns as f32)
                    .max(1.0);
                if scroll && count > 0 {
                    reveal_row(
                        ui,
                        rows.start,
                        focus / columns,
                        vec2(width, height),
                        spacing.y,
                    );
                }
                for row in rows {
                    let start = row * columns;
                    ui.horizontal(|ui| {
                        for index in start..(start + columns).min(count) {
                            if cell(
                                ui,
                                choice(index),
                                index == focus,
                                vec2(width, height),
                                title_rows,
                            )
                            .clicked()
                            {
                                selected = Some(index);
                            }
                        }
                    });
                }
            });
    });
    selected
}

fn cell(
    ui: &mut egui::Ui,
    choice: Choice,
    active: bool,
    size: Vec2,
    title_rows: usize,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        let label = if choice.byline.is_empty() {
            choice.title.clone()
        } else {
            format!("{} · {}", choice.title, choice.byline)
        };
        WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label)
    });
    let color = if active {
        ACCENT
    } else {
        Color32::from_gray(237)
    };
    let fill = if active || response.hovered() {
        SURFACE
    } else {
        BACKGROUND
    };
    let border = if active {
        Stroke::new(2.0_f32, ACCENT)
    } else {
        Stroke::new(1.0_f32, BORDER)
    };
    let painter = ui.painter_at(rect);
    painter.rect(rect, 0, fill, border, StrokeKind::Inside);

    let Choice {
        title,
        title_font,
        byline,
        mut detail,
    } = choice;
    let mut width = (rect.width() - 16.0).max(1.0);
    if title_rows == 1 && !detail.is_empty() {
        let galley =
            painter.layout_no_wrap(std::mem::take(&mut detail), FontId::monospace(11.0), INFO);
        let right = rect.right_center() - vec2(galley.size().x + 8.0, galley.size().y / 2.0);
        width = (width - galley.size().x - 12.0).max(1.0);
        painter.galley(right, galley, INFO);
    }
    let mut title_job = LayoutJob::simple_singleline(
        title.replace(['\r', '\n'], " "),
        title_font.unwrap_or_else(|| FontId::monospace(13.0)),
        color,
    );
    let mut byline_job = LayoutJob::default();
    if !byline.is_empty() {
        let artist = byline.replace(['\r', '\n'], " ");
        if title_rows == 1 {
            title_job.append(&format!("  ·  {artist}"), 0.0, TextFormat::simple(sans_font(13.0), color));
        } else {
            byline_job = LayoutJob::simple_singleline(artist, sans_font(11.0), INFO);
        }
    }
    let detail_job =
        LayoutJob::simple_singleline(detail.replace(['\r', '\n'], " "), FontId::monospace(11.0), INFO);
    let mut position = rect.left_top() + vec2(8.0, 6.0);
    let mut elided = false;
    for (mut job, color, rows) in [
        (title_job, color, title_rows),
        (byline_job, INFO, 1),
        (detail_job, INFO, 1),
    ] {
        if job.text.is_empty() {
            continue;
        }
        job.wrap.max_width = width;
        job.wrap.max_rows = rows;
        job.wrap.break_anywhere = rows == 1;
        let galley = painter.layout_job(job);
        elided |= galley.elided;
        let line_height = galley.size().y;
        painter.galley(position, galley, color);
        position.y += line_height + 1.0;
    }
    if elided {
        response.on_hover_ui(|ui| {
            ui.label(title);
            if !byline.is_empty() {
                ui.label(sans(byline));
            }
        })
    } else {
        response
    }
}

fn hinted_button(hint: &str, action: &str) -> Button<'static> {
    Button::new(pixel(format!("[{hint}] {action}")))
}

fn pixel(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .family(egui::FontFamily::Name(PIXEL_FONT.into()))
        .size(14.0)
}

fn sans(text: impl Into<String>) -> RichText {
    RichText::new(text).family(egui::FontFamily::Name(SANS_FONT.into()))
}

fn sans_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name(SANS_FONT.into()))
}

#[derive(Clone, Copy)]
enum MusicIcon {
    Play,
    Pause,
    Previous,
    Next,
    Shuffle,
}

fn music_button(icon: MusicIcon, label: RichText, stroke: Option<Stroke>) -> impl egui::Widget {
    move |ui: &mut egui::Ui| {
        let icon_id = egui::Id::new("music-icon");
        let mut button = Button::new((egui::Atom::custom(icon_id, vec2(12.0, 12.0)), label))
            .min_size(vec2(0.0, 20.0));
        if let Some(stroke) = stroke {
            button = button.stroke(stroke);
        }
        let layout = button.atom_ui(ui);
        if let Some(rect) = layout.rect(icon_id) {
            let color = ui.style().interact(&layout.response).text_color();
            icon.paint(&ui.painter_at(rect), rect.center(), color);
        }
        layout.response
    }
}

impl MusicIcon {
    fn paint(self, painter: &egui::Painter, center: egui::Pos2, color: Color32) {
        let bar = |x, width| {
            painter.rect_filled(
                Rect::from_center_size(center + vec2(x, 0.0), vec2(width, 10.0)),
                0,
                color,
            );
        };
        let triangle = |base, tip| {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    center + vec2(base, -5.0),
                    center + vec2(tip, 0.0),
                    center + vec2(base, 5.0),
                ],
                color,
                Stroke::NONE,
            ));
        };
        match self {
            Self::Play => triangle(-3.5, 5.0),
            Self::Pause => {
                bar(-2.5, 2.5);
                bar(2.5, 2.5);
            }
            Self::Previous => {
                bar(-4.5, 2.0);
                triangle(4.5, -3.0);
            }
            Self::Next => {
                bar(4.5, 2.0);
                triangle(-4.5, 3.0);
            }
            Self::Shuffle => {
                let stroke = Stroke::new(1.3_f32, color);
                for y in [-3.25, 3.25] {
                    painter.line(
                        vec![
                            center + vec2(-5.0, -y),
                            center + vec2(2.0, y),
                            center + vec2(5.0, y),
                        ],
                        stroke,
                    );
                    painter.line(
                        vec![
                            center + vec2(3.0, y - 1.8),
                            center + vec2(5.0, y),
                            center + vec2(3.0, y + 1.8),
                        ],
                        stroke,
                    );
                }
            }
        }
    }
}

fn progress_bar(progress: f32) -> ProgressBar {
    ProgressBar::new(progress)
        .desired_height(4.0)
        .corner_radius(0)
        .fill(ACCENT)
}

fn move_focus(input: Input, index: usize, columns: usize, count: usize) -> Option<usize> {
    let next = match input {
        Input::Up => index.checked_sub(columns),
        Input::Down => index.checked_add(columns),
        Input::Left if !index.is_multiple_of(columns) => index.checked_sub(1),
        Input::Right if index % columns + 1 < columns => index.checked_add(1),
        _ => None,
    };
    next.filter(|index| *index < count)
}

fn reveal_row(ui: &egui::Ui, first_row: usize, focus_row: usize, size: Vec2, gap: f32) {
    // The virtual list positions its first visible row at the current cursor.
    let first_y = ui.cursor().top() - first_row as f32 * (size.y + gap);
    let focus_y = first_y + focus_row as f32 * (size.y + gap);
    let point = egui::pos2(ui.cursor().left(), focus_y);
    ui.scroll_to_rect(Rect::from_min_size(point, size), None);
}

fn paint_album_cover(painter: &egui::Painter, image: Rect, texture: Option<&egui::TextureHandle>) {
    if let Some(texture) = texture {
        let scale = image.width() / texture.size_vec2().max_elem();
        let image_rect = Rect::from_center_size(image.center(), texture.size_vec2() * scale);
        painter.image(
            texture.id(),
            image_rect,
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        let stroke = Stroke::new(1.0_f32, BORDER);
        painter.rect_stroke(image.shrink(10.0), 0, stroke, StrokeKind::Inside);
        painter.circle_stroke(image.center(), image.width() * 0.28, stroke);
        painter.circle_stroke(image.center(), image.width() * 0.06, stroke);
    }
}

fn cover_cell(
    ui: &mut egui::Ui,
    title: &str,
    texture: Option<&egui::TextureHandle>,
    size: Vec2,
    playing: bool,
    focused: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), title));
    let painter = ui.painter_at(rect);
    let image = Rect::from_min_size(rect.min + vec2(2.0, 2.0), Vec2::splat(rect.width() - 4.0));
    painter.rect_filled(rect, 0, BACKGROUND);
    paint_album_cover(&painter, image, texture);

    let border = if playing {
        ACCENT
    } else if focused || response.hovered() {
        INFO
    } else {
        BORDER
    };
    let border_width = if focused || playing { 2.0_f32 } else { 1.0_f32 };
    painter.rect_stroke(
        rect,
        0,
        Stroke::new(border_width, border),
        StrokeKind::Inside,
    );
    if playing {
        let badge = Rect::from_min_size(rect.min + vec2(5.0, 5.0), vec2(34.0, 18.0));
        painter.rect_filled(badge, 0, BACKGROUND);
        painter.text(
            badge.center(),
            egui::Align2::CENTER_CENTER,
            "NOW",
            FontId::monospace(11.0),
            ACCENT,
        );
    }
    let color = if playing {
        ACCENT
    } else {
        Color32::from_gray(237)
    };
    let mut job = LayoutJob::simple_singleline(
        title.replace(['\r', '\n'], " "),
        FontId::monospace(11.0),
        color,
    );
    job.wrap.max_width = (rect.width() - 12.0).max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    painter.galley(
        rect.left_bottom() + vec2(6.0, -18.0),
        painter.layout_job(job),
        color,
    );
    response.on_hover_text(title)
}

fn count_label(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text).monospace()
}

fn time(duration: Duration) -> String {
    format!("{}:{:02}", duration.as_secs() / 60, duration.as_secs() % 60)
}
