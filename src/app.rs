use std::io;
use std::path::PathBuf;
use std::sync::Arc;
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
use crate::favorites::Favorites;
use crate::library::Library;
use crate::player::{Playback, Player, QueueMode, QueuedTrack, TrackId};

mod favorites_view;
mod now_playing;
mod phone_remote;
use favorites_view::{FavoriteItems, FavoriteTab};
use now_playing::NowPlaying;
use phone_remote::RemotePanel;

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
const UP_NEXT_ROW_HEIGHT: f32 = 18.0;

pub(crate) struct Deckzoid {
    wordmark: egui::TextureHandle,
    library: Load,
    screens: Vec<Screen>,
    scroll_to_focus: bool,
    sidebar_focus: Option<SidebarItem>,
    sidebar_items: Vec<(SidebarItem, Rect)>,
    scroll_to_sidebar_focus: bool,
    artwork: Artwork,
    favorites: Favorites,
    favorite_items: FavoriteItems,
    now_playing: NowPlaying,
    phone_remote: RemotePanel,
    gamepads: Option<Gilrs>,
    player: Player,
}

enum Load {
    Scanning(Receiver<io::Result<Library>>),
    Ready(Arc<Library>),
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
    PlayArtist,
    Shuffle,
    SidebarFocus,
    PhoneRemote,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SidebarItem {
    Previous,
    PlayPause,
    Next,
    PlayArtist,
    ShuffleArtist,
    Cover(usize),
}

#[derive(Clone, Copy)]
enum Screen {
    ArtistAlbums {
        artist: usize,
        focus: usize,
    },
    Artists {
        focus: usize,
    },
    Tracks {
        album: usize,
        artist: usize,
        focus: usize,
    },
    Queue {
        focus: usize,
    },
    NowPlaying,
    Favorites {
        tab: FavoriteTab,
        focus: usize,
    },
}

impl Screen {
    fn next_view(self) -> (Self, &'static str) {
        match self {
            Self::Artists { .. } => (Self::NowPlaying, "Now Playing"),
            Self::NowPlaying => (
                Self::Favorites {
                    tab: FavoriteTab::Albums,
                    focus: 0,
                },
                "Favourites",
            ),
            Self::Favorites { .. } => (Self::Artists { focus: 0 }, "Artists"),
            Self::ArtistAlbums { .. } | Self::Tracks { .. } | Self::Queue { .. } => {
                unreachable!("only root screens cycle")
            }
        }
    }

    fn artist(self) -> Option<usize> {
        match self {
            Self::ArtistAlbums { artist, .. }
            | Self::Tracks { artist, .. }
            | Self::Artists { focus: artist } => Some(artist),
            Self::Queue { .. } | Self::NowPlaying | Self::Favorites { .. } => None,
        }
    }

    fn focus_mut(&mut self) -> Option<&mut usize> {
        match self {
            Self::ArtistAlbums { focus, .. }
            | Self::Artists { focus }
            | Self::Tracks { focus, .. }
            | Self::Favorites { focus, .. }
            | Self::Queue { focus } => Some(focus),
            Self::NowPlaying => None,
        }
    }
}

impl Deckzoid {
    pub(crate) fn new(context: &egui::Context, root: PathBuf, player: Player) -> Self {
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
            screens: vec![Screen::Artists { focus: 0 }],
            scroll_to_focus: false,
            sidebar_focus: None,
            sidebar_items: Vec::new(),
            scroll_to_sidebar_focus: false,
            artwork: Artwork::new(context.clone()),
            favorites: Favorites::open(),
            favorite_items: FavoriteItems::default(),
            now_playing: NowPlaying::new(),
            phone_remote: RemotePanel::default(),
            gamepads: Gilrs::new().ok(),
            player,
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
        if self.sidebar_focus.take().is_some() {
            return;
        }
        if self.screens.len() > 1 {
            self.screens.pop();
            self.scroll_to_focus = true;
        }
    }

    fn input(&mut self, input: Input, columns: usize, playback: &Playback) {
        if matches!(input, Input::PhoneRemote) {
            self.phone_remote.toggle(&self.player);
            return;
        }
        if self.phone_remote.open {
            self.phone_remote.input(input, &self.player);
            return;
        }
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
                self.sidebar_focus = None;
                if matches!(screen, Screen::Queue { .. }) {
                    self.back();
                } else {
                    self.push(Screen::Queue {
                        focus: playback.playing.as_ref().map_or(0, |track| track.slot),
                    });
                }
            }
            Input::Browse => {
                self.sidebar_focus = None;
                let (root, _) = self.screens[0].next_view();
                if matches!(root, Screen::Favorites { .. })
                    && let Load::Ready(library) = &self.library
                {
                    self.favorite_items = FavoriteItems::from_library(library, &self.favorites);
                }
                self.screens = vec![root];
                self.scroll_to_focus = true;
            }
            Input::PlayArtist | Input::Shuffle => {
                if let Some(artist) = self.artist_in_view() {
                    self.play_artist(artist, None, matches!(input, Input::Shuffle));
                }
            }
            Input::SidebarFocus => self.toggle_sidebar_focus(),
            action if self.sidebar_focus.is_some() => self.input_sidebar(action, playback),
            Input::Left | Input::Right if matches!(screen, Screen::Favorites { .. }) => {
                let tab = if matches!(input, Input::Left) {
                    FavoriteTab::Albums
                } else {
                    FavoriteTab::Songs
                };
                self.select_favorite_tab(tab);
            }
            action => {
                let Load::Ready(library) = &self.library else {
                    return;
                };
                let (count, columns) = match screen {
                    Screen::ArtistAlbums { artist, .. } => {
                        (library.artists[artist].albums.len(), columns)
                    }
                    Screen::Artists { .. } => (library.artists.len(), 1),
                    Screen::Tracks { album, .. } => (library.albums[album].tracks.len(), 1),
                    Screen::Queue { .. } => (playback.queue.len(), 1),
                    Screen::Favorites { tab, .. } => (self.favorite_items.count(tab), 1),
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

    fn select_favorite_tab(&mut self, tab: FavoriteTab) {
        if let Some(Screen::Favorites {
            tab: current,
            focus,
        }) = self.screens.last_mut()
            && *current != tab
        {
            *current = tab;
            *focus = 0;
            self.scroll_to_focus = true;
            self.sidebar_focus = None;
        }
    }

    fn activate(&mut self, index: usize) {
        let Load::Ready(library) = &self.library else {
            return;
        };
        self.sidebar_focus = None;
        let Some(focus) = self.screens.last_mut().and_then(Screen::focus_mut) else {
            return;
        };
        *focus = index;
        match self.screen() {
            Screen::ArtistAlbums { artist, .. } => {
                let album = library.artists[artist].albums[index];
                self.push(Screen::Tracks {
                    album,
                    artist,
                    focus: 0,
                });
            }
            Screen::Artists { .. } => self.push(Screen::ArtistAlbums {
                artist: index,
                focus: 0,
            }),
            Screen::Tracks { .. } => self.play_focused_track(),
            Screen::Queue { .. } => self.player.jump(index),
            Screen::Favorites {
                tab: FavoriteTab::Songs,
                ..
            } => self.play_focused_track(),
            Screen::Favorites {
                tab: FavoriteTab::Albums,
                ..
            } => {
                if let Some(&album) = self.favorite_items.albums.get(index)
                    && let Some(artist) = artist_for_album(library, album)
                {
                    self.push(Screen::Tracks { album, artist, focus: 0 });
                }
            }
            Screen::NowPlaying => {}
        }
    }

    fn play_focused_track(&self) {
        match self.screen() {
            Screen::Tracks {
                album,
                artist,
                focus,
            } => {
                self.play_artist(artist, Some(TrackId { album, track: focus }), false);
            }
            Screen::Favorites {
                tab: FavoriteTab::Songs,
                focus,
            } => {
                if let Load::Ready(library) = &self.library
                    && let Some(&track) = self.favorite_items.songs.get(focus)
                    && let Some(artist) = artist_for_album(library, track.album)
                {
                    self.play_artist(artist, Some(track), false);
                }
            }
            _ => {}
        }
    }

    fn play_artist(&self, artist: usize, start: Option<TrackId>, shuffled: bool) {
        let Load::Ready(library) = &self.library else {
            return;
        };
        let Some(artist) = library.artists.get(artist) else {
            return;
        };
        let mode = if shuffled {
            QueueMode::ShuffledArtist
        } else {
            QueueMode::Artist
        };
        let tracks: Vec<_> = artist
            .albums
            .iter()
            .filter_map(|&album| library.albums.get(album).map(|details| (album, details)))
            .flat_map(|(album, details)| {
                details
                    .tracks
                    .iter()
                    .enumerate()
                    .map(move |(track, item)| QueuedTrack {
                        id: TrackId { album, track },
                        path: item.path.clone(),
                        title: item.title.as_str().into(),
                        artist: item.artist.as_str().into(),
                    })
            })
            .collect();
        let start = if let Some(start) = start {
            let Some(index) = tracks.iter().position(|track| track.id == start) else {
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
            .find_map(|screen| screen.artist())
    }

    fn first_sidebar_item(&self) -> Option<SidebarItem> {
        self.sidebar_items
            .iter()
            .find(|(item, _)| *item == SidebarItem::PlayPause)
            .or_else(|| self.sidebar_items.first())
            .map(|(item, _)| *item)
    }

    fn toggle_sidebar_focus(&mut self) {
        if self.sidebar_focus.take().is_none() {
            self.sidebar_focus = self.first_sidebar_item();
            self.scroll_to_sidebar_focus = self.sidebar_focus.is_some();
        }
    }

    fn input_sidebar(&mut self, input: Input, playback: &Playback) {
        let Some(focus) = self.sidebar_focus else {
            return;
        };
        if matches!(input, Input::Open) {
            self.activate_sidebar(focus, playback);
        } else if let Some(next) = sidebar_neighbor(&self.sidebar_items, focus, input) {
            self.sidebar_focus = Some(next);
            self.scroll_to_sidebar_focus = true;
        }
    }

    fn activate_sidebar(&mut self, item: SidebarItem, playback: &Playback) {
        match item {
            SidebarItem::Previous => self.player.step(-1),
            SidebarItem::PlayPause => self.input(Input::Pause, 1, playback),
            SidebarItem::Next => self.player.step(1),
            SidebarItem::PlayArtist | SidebarItem::ShuffleArtist => {
                if let Some(artist) = self.artist_in_view() {
                    self.play_artist(
                        artist,
                        None,
                        item == SidebarItem::ShuffleArtist,
                    );
                }
            }
            SidebarItem::Cover(index) => {
                if let Load::Ready(library) = &self.library
                    && let Some(artist) = self.artist_in_view()
                    && let Some(&album) = library.artists[artist].albums.get(index)
                {
                    self.play_artist(
                        artist,
                        Some(TrackId { album, track: 0 }),
                        false,
                    );
                }
            }
        }
    }

    fn register_sidebar_button(&mut self, ui: &egui::Ui, item: SidebarItem, response: &Response) {
        if response.enabled() {
            self.sidebar_items.push((item, response.rect));
            if self.sidebar_focus == Some(item) {
                ui.painter().rect_stroke(
                    response.rect, 2, Stroke::new(1.5_f32, ACCENT), StrokeKind::Inside,
                );
                if self.scroll_to_sidebar_focus {
                    response.scroll_to_me(None);
                }
            }
        }
    }

    fn poll(
        &mut self,
        context: &egui::Context,
        columns: usize,
        playback: &Playback,
    ) {
        if let Load::Scanning(receiver) = &self.library {
            match receiver.try_recv() {
                Ok(Ok(library)) => {
                    let library = Arc::new(library);
                    self.favorite_items = FavoriteItems::from_library(&library, &self.favorites);
                    self.phone_remote.set_library(Arc::clone(&library));
                    self.library = Load::Ready(library);
                }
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
                        PadButton::RightTrigger2 => Some(Input::PlayArtist),
                        PadButton::LeftTrigger2 => Some(Input::SidebarFocus),
                        PadButton::LeftTrigger => Some(Input::Previous),
                        PadButton::RightTrigger => Some(Input::Next),
                        PadButton::RightThumb => Some(Input::PhoneRemote),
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
                    (Key::P, Input::PlayArtist),
                    (Key::C, Input::SidebarFocus),
                    (Key::Q, Input::Previous),
                    (Key::E, Input::Next),
                    (Key::M, Input::PhoneRemote),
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
        if library.albums.is_empty() && !matches!(self.screen(), Screen::Favorites { .. }) {
            ui.label("No supported tracks in this folder. Mount your music card or launch with --music DIRECTORY.");
            return;
        }

        let screen = self.screen();
        let scroll = self.scroll_to_focus;
        let selected = match screen {
            Screen::ArtistAlbums { artist, focus } => {
                let details = &library.artists[artist];
                ui.add(Label::new(sans(&details.name).heading()).truncate());
                let stats = format!(
                    "{}  /  {}",
                    count_label(details.albums.len(), "ALBUM", "ALBUMS"),
                    count_label(details.track_count, "TRACK", "TRACKS")
                );
                ui.label(mono(stats).color(INFO));
                let choice = |index: usize| {
                    let album_index = details.albums[index];
                    let album = &library.albums[album_index];
                    Choice {
                        title: album.title.clone(),
                        detail: count_label(album.tracks.len(), "track", "tracks"),
                        cover: self.artwork.texture(album_index, album).cloned(),
                        ..Choice::default()
                    }
                };
                render_choices(
                    ui,
                    ("artist-albums", artist),
                    details.albums.len(),
                    ChoiceLayout::Albums(columns),
                    focus,
                    scroll,
                    choice,
                )
            }
            Screen::Artists { focus } => {
                ui.heading(sans("Artists"));
                ui.label(mono(count_label(library.artists.len(), "ARTIST", "ARTISTS")).color(INFO));
                if library.unreadable_entries > 0 {
                    ui.label(format!(
                        "{} entries could not be read.",
                        library.unreadable_entries
                    ));
                }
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
            Screen::Tracks { album, focus, .. } => {
                let details = &library.albums[album];
                ui.heading(sans(&details.title));
                ui.add(Label::new(sans(&details.artist).color(INFO)).truncate());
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
                    self.artwork.cover(album, &library.albums[album])
                });
                self.now_playing
                    .render(ui, library, playing, cover, &mut self.favorites);
                None
            }
            Screen::Favorites { tab, focus } => {
                ui.heading(sans("Favourites"));
                let selected_tab = favorites_view::render_tabs(ui, tab);
                if selected_tab != tab {
                    self.select_favorite_tab(selected_tab);
                    return;
                }
                if let Some(notice) = self.favorites.notice() {
                    ui.label(mono(notice).color(ACCENT));
                }
                self.favorite_items
                    .render_items(ui, library, &mut self.artwork, tab, focus, scroll)
            }
            Screen::Queue { focus } => {
                ui.heading(sans("Queue"));
                if let Some(mode) = playback.mode {
                    let label = match mode {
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
        let spacing = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.0;
        Frame::new()
            .inner_margin(egui::Margin::symmetric(PLAYER_MARGIN, 4))
            .show(ui, |ui| {
                let hint = if self.sidebar_focus.is_some() {
                    "[L2] Library"
                } else {
                    "[L2] Focus sidebar"
                };
                ui.label(pixel(hint).size(10.0).color(INFO.gamma_multiply(0.82)));
            });
        self.render_volume(ui, playback.volume);
        sidebar_divider(ui);
        Frame::new()
            .inner_margin(egui::Margin::symmetric(PLAYER_MARGIN, 8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(mono("NOW PLAYING").size(10.0).color(ACCENT.gamma_multiply(0.82)));
                    if playback.mode.is_some() || artist.is_some() {
                        ui.label(mono("ARTIST MODE").size(10.0).color(INFO));
                    }
                });
            });
        sidebar_divider(ui);
        Frame::new()
            .inner_margin(PLAYER_MARGIN)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = spacing;
                self.render_player_body(ui, playback);
            });
        if let Some(artist) = artist {
            sidebar_divider(ui);
            Frame::new().inner_margin(PLAYER_MARGIN).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = spacing;
                self.render_covers(ui, artist, playback, cover_columns);
            });
        }
        ui.spacing_mut().item_spacing.y = spacing;
    }

    fn render_volume(&self, ui: &mut egui::Ui, mut volume: u8) {
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click_and_drag());
        if (response.clicked() || response.dragged() || response.is_pointer_button_down_on())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let fraction = ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            let new_volume = (fraction * 100.0).round() as u8;
            if new_volume != volume {
                self.player.set_volume(new_volume);
                volume = new_volume;
            }
        }
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(WidgetType::Slider, true, "Volume");
            info.value = Some(f64::from(volume));
            info
        });
        response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0, SURFACE.lerp_to_gamma(BORDER, 0.45));
        let fill = Rect::from_min_size(
            rect.min,
            vec2(rect.width() * f32::from(volume) / 100.0, rect.height()),
        );
        painter.rect_filled(fill, 0, SURFACE.lerp_to_gamma(ACCENT, 0.23));
        let padding = f32::from(PLAYER_MARGIN);
        painter.text(
            rect.left_center() + vec2(padding, 0.0),
            egui::Align2::LEFT_CENTER,
            "VOLUME",
            pixel_font(12.0),
            Color32::WHITE,
        );
        painter.text(
            rect.right_center() - vec2(padding, 0.0),
            egui::Align2::RIGHT_CENTER,
            format!("{volume}%"),
            pixel_font(11.0),
            INFO,
        );
    }

    fn render_player_body(&mut self, ui: &mut egui::Ui, playback: &Playback) {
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
            self.render_up_next(ui, playback, false);
        } else {
            ui.label("Nothing playing");
        }
        if let Some(error) = &playback.error {
            ui.label(mono(error).color(ACCENT));
        }

        ui.add_space(4.0);
        self.render_transport(ui, playback, false);

    }

    fn render_up_next(&self, ui: &mut egui::Ui, playback: &Playback, single_line: bool) {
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
        let render = |ui: &mut egui::Ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(bounds));
            ui.label(pixel("UP NEXT").size(11.0).color(ACCENT.gamma_multiply(0.72)));
            let title = pixel(track.title.as_str()).size(11.0).color(INFO);
            let artist_color = INFO.gamma_multiply(0.76);
            if single_line {
                let title_width = ui.available_width() * 0.62;
                ui.scope(|ui| {
                    ui.set_max_width(title_width);
                    ui.add(Label::new(title).truncate()).on_hover_text(&track.title);
                });
                let artist = pixel(format!("· {}", track.artist))
                    .size(11.0)
                    .color(artist_color);
                ui.add(Label::new(artist).truncate()).on_hover_text(&track.artist);
            } else {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let artist = pixel(track.artist.as_str()).size(10.0).color(artist_color);
                    ui.add(Label::new(title).truncate()).on_hover_text(&track.title);
                    ui.add(Label::new(artist).truncate()).on_hover_text(&track.artist);
                });
            }
        };
        if single_line {
            ui.allocate_ui_with_layout(
                vec2(bounds.width(), UP_NEXT_ROW_HEIGHT),
                Layout::left_to_right(Align::Center),
                render,
            );
        } else {
            ui.horizontal_top(render);
        }
    }

    fn render_transport(&mut self, ui: &mut egui::Ui, playback: &Playback, in_seek_bar: bool) {
        let playing = playback.playing.as_ref();
        ui.horizontal_wrapped(|ui| {
            if in_seek_bar {
                ui.spacing_mut().item_spacing.x = 14.0;
            }
            let previous = playing.is_some_and(|track| track.slot > 0);
            let next = playback.next_track().is_some();
            let (icon, action) = match playing {
                Some(track) if track.paused => (MusicIcon::Play, "Resume"),
                Some(_) => (MusicIcon::Pause, "Pause"),
                None => (MusicIcon::Play, "Play"),
            };
            let play = playing.is_some() || matches!(self.screen(), Screen::Tracks { .. });
            for (item, enabled, icon, hint, action) in [
                (SidebarItem::Previous, previous, MusicIcon::Previous, "L1", "Prev"),
                (SidebarItem::PlayPause, play, icon, "X", action),
                (SidebarItem::Next, next, MusicIcon::Next, "R1", "Next"),
            ] {
                let response = ui.add_enabled(enabled, transport_button(icon, hint, action, in_seek_bar));
                if !in_seek_bar {
                    self.register_sidebar_button(ui, item, &response);
                }
                if response.clicked() {
                    self.activate_sidebar(item, playback);
                }
            }
        });
    }

    fn render_now_playing_controls(&mut self, ui: &mut egui::Ui, playback: &Playback) {
        let playing = playback.playing.as_ref();
        let elapsed = playing.map_or(Duration::ZERO, |track| track.position);
        let total = playing
            .and_then(|track| track.duration)
            .filter(|duration| !duration.is_zero());
        let progress = total.map_or(0.0, |total| {
            elapsed.div_duration_f32(total).clamp(0.0, 1.0)
        });
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut bar = Frame::new()
            .fill(BORDER)
            .inner_margin(egui::Margin::symmetric(PANEL_MARGIN, 4))
            .begin(ui);
        bar.content_ui.set_min_width(bar.content_ui.available_width());
        // Reserve the fill shape before drawing controls, then size it to the finished bar.
        let fill = bar.content_ui.painter().add(egui::Shape::Noop);
        bar.content_ui.horizontal(|ui| {
            ui.visuals_mut().button_frame = false;
            self.render_transport(ui, playback, true);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if playing.is_some() {
                    let timestamp = total.map_or_else(
                        || time(elapsed),
                        |total| format!("{} / {}", time(elapsed), time(total)),
                    );
                    ui.label(mono(timestamp).size(12.0).color(Color32::WHITE));
                }
            });
        });
        let response = bar.end(ui);
        let rect = response.rect;
        if progress > 0.0 {
            let width = rect.width() * progress;
            let filled = Rect::from_min_size(rect.min, vec2(width, rect.height()));
            ui.painter().set(
                fill,
                egui::Shape::rect_filled(filled, 0, BORDER.lerp_to_gamma(ACCENT, 0.25)),
            );
        }
        response.widget_info(|| {
            let mut info = WidgetInfo::new(WidgetType::ProgressIndicator);
            info.value = Some(f64::from(progress) * 100.0);
            info
        });
        Frame::new()
            .inner_margin(egui::Margin::symmetric(PANEL_MARGIN, 4))
            .show(ui, |ui| {
                ui.set_min_height(UP_NEXT_ROW_HEIGHT);
                self.render_up_next(ui, playback, true);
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
        ui.add(Label::new(sans(&details.name).strong()).truncate());
        ui.horizontal_wrapped(|ui| {
            let play = music_button(
                MusicIcon::Play,
                pixel("R2 Play artist").size(13.0),
                Some(Stroke::new(1.0_f32, ACCENT)),
            );
            let response = ui.add(play);
            self.register_sidebar_button(ui, SidebarItem::PlayArtist, &response);
            if response.clicked() {
                self.activate_sidebar(SidebarItem::PlayArtist, playback);
            }
            let response = ui
                .add(music_button(
                    MusicIcon::Shuffle,
                    pixel("Menu Shuffle").size(13.0),
                    None,
                ))
                .on_hover_text("Shuffle artist");
            self.register_sidebar_button(ui, SidebarItem::ShuffleArtist, &response);
            if response.clicked() {
                self.activate_sidebar(SidebarItem::ShuffleArtist, playback);
            }
        });
        ui.add_space(4.0);
        ui.label(RichText::new("Album covers").strong());
        let Load::Ready(library) = &self.library else {
            return;
        };
        let details = &library.artists[artist];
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
                        let item = SidebarItem::Cover(index);
                        let focused = self.sidebar_focus == Some(item);
                        let response = cover_cell(
                            ui,
                            &entry.title,
                            texture,
                            size,
                            Some(album) == playing_album,
                            focused,
                        );
                        self.sidebar_items.push((item, response.rect));
                        if focused && self.scroll_to_sidebar_focus {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            selected_album = Some(item);
                        }
                    }
                });
            }
        });
        if let Some(item) = selected_album {
            self.sidebar_focus = Some(item);
            self.activate_sidebar(item, playback);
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
        self.poll(context, columns, &playback);
        self.artwork.poll(context);

        egui::TopBottomPanel::top("header")
            .frame(
                Frame::new()
                    .fill(SURFACE)
                    .inner_margin(egui::Margin::symmetric(PANEL_MARGIN, 4)),
            )
            .show(context, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.spacing_mut().button_padding.x = 3.0;
                ui.horizontal(|ui| {
                    let size = self.wordmark.size_vec2();
                    ui.add(
                        egui::Image::from_texture(&self.wordmark)
                            .fit_to_exact_size(size * (92.0 / size.x))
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
                        if (self.screens.len() > 1 || self.sidebar_focus.is_some())
                            && ui.add(hinted_button("B", "Back")).clicked()
                        {
                            self.back();
                        }
                        let remote = if self.phone_remote.active() {
                            "Remote on"
                        } else {
                            "Phone remote"
                        };
                        if ui.add(hinted_button("R3", remote)).clicked() {
                            self.phone_remote.toggle(&self.player);
                        }
                    });
                });
            });

        let now_playing = matches!(self.screen(), Screen::NowPlaying);
        self.sidebar_items.clear();
        if !now_playing {
            self.now_playing.reset();
            SidePanel::right("player")
                .resizable(false)
                .exact_width(player_width)
                .frame(Frame::new().fill(SURFACE))
                .show(context, |ui| {
                    ScrollArea::vertical()
                        .id_salt(("player-content", self.artist_in_view()))
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.render_player(ui, &playback, cover_columns));
                });
        }
        self.scroll_to_sidebar_focus = false;
        if self.sidebar_focus.is_some_and(|focus| {
            !self.sidebar_items.iter().any(|(item, _)| *item == focus)
        }) {
            self.sidebar_focus = self.first_sidebar_item();
            self.scroll_to_sidebar_focus = self.sidebar_focus.is_some();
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
                if let Screen::Favorites { tab, .. } = self.screen()
                    && self.sidebar_focus.is_none()
                {
                    let mut hints = String::from("[Left/Right] Tabs");
                    if self.favorite_items.count(tab) > 0 {
                        hints.push_str("    [Up/Down] Browse    [A] ");
                        hints.push_str(match tab {
                            FavoriteTab::Albums => "Open album",
                            FavoriteTab::Songs => "Play song",
                        });
                    }
                    ui.label(pixel(hints).color(INFO));
                    return;
                }
                let action = if self.sidebar_focus.is_some() {
                    "Select"
                } else {
                    match self.screen() {
                        Screen::Tracks { .. } | Screen::Queue { .. } => "Play track",
                        Screen::Artists { .. } => "Open artist",
                        Screen::ArtistAlbums { .. } => "Open album",
                        Screen::Favorites { .. } => {
                            unreachable!("Favourites displays its own controls")
                        }
                        Screen::NowPlaying => unreachable!("Now Playing has transport controls"),
                    }
                };
                let target = if self.sidebar_focus.is_some() {
                    "Sidebar"
                } else {
                    "Browse"
                };
                ui.label(pixel(format!("[D-pad] {target}    [A] {action}")).color(INFO));
            });

        egui::CentralPanel::default()
            .frame(Frame::new().fill(BACKGROUND).inner_margin(PANEL_MARGIN))
            .show(context, |ui| self.render_library(ui, columns, &playback));

        self.phone_remote.show(context, &self.player);
    }
}

fn artist_for_album(library: &Library, album: usize) -> Option<usize> {
    library
        .artists
        .iter()
        .position(|artist| artist.albums.contains(&album))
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
    cover: Option<egui::TextureHandle>,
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
    mut choice: impl FnMut(usize) -> Choice,
) -> Option<usize> {
    let (columns, height, show_cover) = match layout {
        ChoiceLayout::Albums(columns) => (columns, 64.0, true),
        ChoiceLayout::Rows => (1, 28.0, false),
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
                                show_cover,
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
    show_cover: bool,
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
        cover,
    } = choice;
    let mut text_left = rect.left() + 8.0;
    if show_cover {
        let cover_rect = Rect::from_min_size(
            egui::pos2(text_left, rect.center().y - 24.0),
            Vec2::splat(48.0),
        );
        painter.rect_filled(cover_rect, 0, BACKGROUND);
        paint_album_cover(&painter, cover_rect.shrink(1.0), cover.as_ref());
        painter.rect_stroke(
            cover_rect,
            0,
            Stroke::new(1.0_f32, BORDER),
            StrokeKind::Inside,
        );
        text_left = cover_rect.right() + 8.0;
    }
    let mut width = (rect.right() - text_left - 8.0).max(1.0);
    if !show_cover && !detail.is_empty() {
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
        if show_cover {
            byline_job = LayoutJob::simple_singleline(artist, sans_font(11.0), INFO);
        } else {
            title_job.append(
                &format!("  ·  {artist}"),
                0.0,
                TextFormat::simple(sans_font(13.0), color),
            );
        }
    }
    let detail_job =
        LayoutJob::simple_singleline(detail.replace(['\r', '\n'], " "), FontId::monospace(11.0), INFO);
    let lines = [
        (title_job, color, if show_cover { 2 } else { 1 }),
        (byline_job, INFO, 1),
        (detail_job, INFO, 1),
    ]
    .map(|(mut job, color, rows)| {
        job.wrap.max_width = width;
        job.wrap.max_rows = rows;
        job.wrap.break_anywhere = rows == 1;
        (!job.text.is_empty()).then(|| (painter.layout_job(job), color))
    });
    let top = if show_cover {
        let height: f32 = lines
            .iter()
            .flatten()
            .map(|(line, _)| line.size().y + 1.0)
            .sum();
        rect.center().y - (height - 1.0) / 2.0
    } else {
        rect.top() + 6.0
    };
    let mut position = egui::pos2(text_left, top);
    let mut elided = false;
    for (galley, color) in lines.into_iter().flatten() {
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
    RichText::new(text).font(pixel_font(14.0))
}

fn pixel_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name(PIXEL_FONT.into()))
}

fn paint_bold_pixel(
    painter: &egui::Painter,
    position: egui::Pos2,
    galley: std::sync::Arc<egui::Galley>,
    color: Color32,
) {
    // Geist Pixel Square is single-weight. A slightly offset second pass thickens the strokes.
    painter.galley(position, galley.clone(), color);
    painter.galley(position + vec2(0.6, 0.0), galley, color);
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

fn transport_button(
    icon: MusicIcon,
    hint: &'static str,
    action: &'static str,
    in_seek_bar: bool,
) -> impl egui::Widget {
    move |ui: &mut egui::Ui| {
        let label = format!("{hint} {action}");
        if !in_seek_bar {
            return egui::Widget::ui(music_button(icon, pixel(label).size(13.0), None), ui);
        }

        let icon_id = egui::Id::new("transport-icon");
        let name_id = egui::Id::new("transport-action");
        let name = ui.painter().layout_no_wrap(
            action.to_ascii_uppercase(),
            pixel_font(11.0),
            Color32::PLACEHOLDER,
        );
        let layout = Button::new((
            pixel(hint).size(13.0),
            egui::Atom::custom(icon_id, vec2(17.0, 17.0)),
            egui::Atom::custom(name_id, name.size() + vec2(0.6, 0.0)),
        ))
        .min_size(vec2(0.0, 20.0))
        .atom_ui(ui);
        let color = ui.style().interact(&layout.response).text_color();
        if let Some(rect) = layout.rect(icon_id) {
            icon.paint(&ui.painter_at(rect), rect.center(), color);
        }
        if let Some(rect) = layout.rect(name_id) {
            paint_bold_pixel(&ui.painter_at(rect), rect.min, name, color);
        }
        layout
            .response
            .widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &label));
        layout.response
    }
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

fn sidebar_divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0, BORDER);
}

fn sidebar_neighbor(
    items: &[(SidebarItem, Rect)],
    focus: SidebarItem,
    input: Input,
) -> Option<SidebarItem> {
    let (_, origin) = items.iter().find(|(item, _)| *item == focus)?;
    let (horizontal, sign) = match input {
        Input::Left => (true, -1.0),
        Input::Right => (true, 1.0),
        Input::Up => (false, -1.0),
        Input::Down => (false, 1.0),
        _ => return None,
    };
    items
        .iter()
        .filter_map(|(item, rect)| {
            let same_row = rect.top() < origin.bottom() && origin.top() < rect.bottom();
            if horizontal != same_row {
                return None;
            }
            let offset = rect.center() - origin.center();
            let (along, across) = if horizontal { (offset.x, offset.y) } else { (offset.y, offset.x) };
            (along * sign > 0.0).then_some((*item, along.abs(), across.abs()))
        })
        .min_by(|left, right| left.1.total_cmp(&right.1).then(left.2.total_cmp(&right.2)))
        .map(|(item, _, _)| item)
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
