use eframe::egui::{Button, Ui, vec2};

use super::{
    ACCENT, BACKGROUND, Choice, ChoiceLayout, INFO, SURFACE, count_label, mono, render_choices,
    sans, sans_font,
};
use crate::artwork::Artwork;
use crate::favorites::Favorites;
use crate::library::Library;
use crate::player::TrackId;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FavoriteTab {
    Albums,
    Songs,
}

#[derive(Default)]
pub(super) struct FavoriteItems {
    pub(super) albums: Vec<usize>,
    pub(super) songs: Vec<TrackId>,
}

impl FavoriteItems {
    pub(super) fn from_library(library: &Library, favorites: &Favorites) -> Self {
        let mut items = Self::default();
        for (album_index, album) in library.albums.iter().enumerate() {
            if favorites.contains(&album.favorite_key) {
                items.albums.push(album_index);
            }
            for (track_index, track) in album.tracks.iter().enumerate() {
                if favorites.contains(&track.favorite_key) {
                    items.songs.push(TrackId {
                        album: album_index,
                        track: track_index,
                    });
                }
            }
        }
        items.songs.sort_by_cached_key(|id| {
            let album = &library.albums[id.album];
            let track = &album.tracks[id.track];
            (track.title.to_lowercase(), track.artist.to_lowercase())
        });
        items
    }

    pub(super) fn count(&self, tab: FavoriteTab) -> usize {
        match tab {
            FavoriteTab::Albums => self.albums.len(),
            FavoriteTab::Songs => self.songs.len(),
        }
    }

    pub(super) fn render_items(
        &self,
        ui: &mut Ui,
        library: &Library,
        artwork: &mut Artwork,
        tab: FavoriteTab,
        focus: usize,
        scroll: bool,
    ) -> Option<usize> {
        let count = self.count(tab);
        if count == 0 {
            let message = match tab {
                FavoriteTab::Albums => "Save an album from Now Playing to see it here.",
                FavoriteTab::Songs => "Save a song from Now Playing to see it here.",
            };
            ui.add_space(6.0);
            ui.label(sans(message).color(INFO));
            return None;
        }

        match tab {
            FavoriteTab::Albums => {
                ui.label(mono(count_label(count, "ALBUM", "ALBUMS")).color(INFO));
                render_choices(ui, "favorite-albums", count, ChoiceLayout::Albums(1), focus, scroll, |index| {
                    let album_index = self.albums[index];
                    let album = &library.albums[album_index];
                    Choice {
                        title: album.title.clone(),
                        title_font: Some(sans_font(14.0)),
                        byline: album.artist.clone(),
                        detail: count_label(album.tracks.len(), "track", "tracks"),
                        cover: artwork.texture(album_index, album).cloned(),
                    }
                })
            }
            FavoriteTab::Songs => {
                ui.label(mono(count_label(count, "SONG", "SONGS")).color(INFO));
                render_choices(ui, "favorite-songs", count, ChoiceLayout::Rows, focus, scroll, |index| {
                    let id = self.songs[index];
                    let album = &library.albums[id.album];
                    let track = &album.tracks[id.track];
                    Choice {
                        title: track.title.clone(),
                        byline: format!("{} · {}", track.artist, album.title),
                        ..Choice::default()
                    }
                })
            }
        }
    }
}

pub(super) fn render_tabs(ui: &mut Ui, current: FavoriteTab) -> FavoriteTab {
    let mut selected = current;
    ui.horizontal(|ui| {
        for (tab, label) in [(FavoriteTab::Albums, "Albums"), (FavoriteTab::Songs, "Songs")] {
            let active = tab == current;
            let color = if active { BACKGROUND } else { INFO };
            let fill = if active { ACCENT } else { SURFACE };
            let button = Button::new(sans(label).size(12.0).strong().color(color))
                .fill(fill)
                .min_size(vec2(76.0, 27.0));
            if ui.add(button).clicked() {
                selected = tab;
            }
        }
    });
    selected
}
