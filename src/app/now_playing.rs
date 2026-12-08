use std::time::{Duration, Instant};

use eframe::egui::text::LayoutJob;
use eframe::egui::{
    Button, Color32, Event, FontId, Mesh, Painter, Pos2, Rect, Sense, Stroke, StrokeKind,
    TouchDeviceId, TouchId, TouchPhase, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};

use super::{
    ACCENT, BACKGROUND, BORDER, INFO, PANEL_MARGIN, SURFACE, paint_album_cover, paint_bold_pixel,
    pixel, pixel_font,
};
use crate::artwork::AlbumCover;
use crate::favorites::Favorites;
use crate::library::{Album, Library};
use crate::player::{Playing, TrackId};

const SLIDE_DURATION: Duration = Duration::from_millis(420);
const FAVORITE_HEIGHT: f32 = 34.0;
const FAVORITE_GAP: f32 = 6.0;
const TAP_SLOP: f32 = 12.0;

pub(super) struct NowPlaying {
    motion: Option<TrackMotion>,
    favorites: Favorites,
    favorite_tap: Option<FavoriteTap>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FavoriteTarget {
    Album(usize),
    Song(TrackId),
}

struct FavoriteTap {
    touch: (TouchDeviceId, TouchId),
    target: FavoriteTarget,
    start: Pos2,
}

struct TrackMotion {
    track: TrackId,
    from: f32,
    started: Instant,
}

impl TrackMotion {
    fn position(&self, now: Instant) -> f32 {
        let target = self.track.track as f32;
        let elapsed = now.duration_since(self.started);
        if elapsed >= SLIDE_DURATION {
            return target;
        }
        let progress = elapsed.as_secs_f32() / SLIDE_DURATION.as_secs_f32();
        let eased = progress * progress * (3.0 - 2.0 * progress);
        self.from + (target - self.from) * eased
    }
}

impl NowPlaying {
    pub(super) fn new() -> Self {
        Self {
            motion: None,
            favorites: Favorites::open(),
            favorite_tap: None,
        }
    }

    pub(super) fn reset(&mut self) {
        self.motion = None;
        self.favorite_tap = None;
    }

    pub(super) fn render(
        &mut self,
        ui: &mut Ui,
        library: &Library,
        playing: Option<&Playing>,
        cover: Option<&AlbumCover>,
    ) {
        let Some(playing) = playing else {
            self.reset();
            ui.centered_and_justified(|ui| ui.label("Nothing playing"));
            return;
        };
        let album = &library.albums[playing.id.album];
        let current = playing.id.track;
        let now = Instant::now();
        let target = current as f32;
        if self
            .motion
            .as_ref()
            .is_none_or(|motion| motion.track != playing.id)
        {
            let from = self
                .motion
                .as_ref()
                .filter(|motion| motion.track.album == playing.id.album)
                .map_or(target, |motion| motion.position(now));
            self.motion = Some(TrackMotion {
                track: playing.id,
                from,
                started: now,
            });
        }
        let position = self
            .motion
            .as_ref()
            .map_or(target, |motion| motion.position(now));
        if position != target {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }

        let (space, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let backdrop = space
            .expand(f32::from(PANEL_MARGIN))
            .intersect(ui.clip_rect());
        let colors = cover.and_then(|cover| cover.colors).unwrap_or([BORDER; 2]);
        paint_color_wash(&ui.painter_at(backdrop), backdrop, colors);

        let metadata = ui.painter_at(space);
        let title_left = space.left() + 44.0;
        let metadata_width = (space.right() - title_left - 12.0).max(1.0);
        let title_color = Color32::from_gray(237);
        let title = text_line(
            &metadata,
            &album.title,
            pixel_font(36.0),
            title_color,
            metadata_width,
        );
        let artist_color = INFO.gamma_multiply(0.65);
        let artist = text_line(
            &metadata,
            &album.tracks[current].artist.to_uppercase(),
            pixel_font(9.0),
            artist_color,
            metadata_width,
        );
        let title_top = space.top() + 2.0;
        let artist_top = title_top + title.size().y + 3.0;
        let content_top = (artist_top + artist.size().y + 8.0).min(space.bottom());
        paint_bold_pixel(&metadata, pos2(title_left, title_top), title, title_color);
        paint_bold_pixel(&metadata, pos2(title_left, artist_top), artist, artist_color);

        let split = space.left() + space.width() * (2.0 / 3.0);
        let half_gap = (space.width() * 0.01).min(10.0);
        let list = Rect::from_min_max(
            pos2(space.left(), content_top),
            pos2(split - half_gap, space.bottom()),
        );
        let list_center = list.center();
        let row_height = (list.height() / 9.0).clamp(30.0, 46.0);
        let title_width = (list.width() - 58.0).max(1.0);

        let cover_column = Rect::from_min_max(pos2(split + half_gap, content_top), space.max);
        let notice_height = self.favorites.notice().map_or(0.0, |_| 18.0);
        let controls_height = FAVORITE_HEIGHT + FAVORITE_GAP + notice_height;
        let cover_size = cover_column
            .width()
            .min(cover_column.height() - controls_height)
            .max(0.0);
        let group = Rect::from_center_size(
            cover_column.center(),
            vec2(cover_column.width(), cover_size + controls_height),
        );
        let artwork = Rect::from_min_size(
            pos2(group.center().x - cover_size / 2.0, group.top()),
            Vec2::splat(cover_size),
        );
        let cover_painter = ui.painter_at(artwork);
        cover_painter.rect_filled(artwork, 0, SURFACE);
        paint_album_cover(
            &cover_painter,
            artwork.shrink(2.0),
            cover.map(|cover| &cover.texture),
        );
        cover_painter.rect_stroke(artwork, 0, Stroke::new(1.0_f32, BORDER), StrokeKind::Inside);

        let buttons = Rect::from_center_size(
            pos2(
                group.center().x,
                artwork.bottom() + FAVORITE_GAP + FAVORITE_HEIGHT / 2.0,
            ),
            vec2(group.width().min(240.0), FAVORITE_HEIGHT),
        );
        self.render_favorites(ui, buttons, album, playing.id);

        let painter = ui.painter_at(list);
        let highlight = Rect::from_center_size(list_center, vec2(list.width(), row_height - 5.0));
        painter.rect(
            highlight,
            0,
            SURFACE,
            Stroke::new(1.0_f32, BORDER),
            StrokeKind::Inside,
        );
        painter.rect_filled(
            Rect::from_min_size(highlight.min, vec2(2.0, highlight.height())),
            0,
            ACCENT,
        );

        // A little overscan keeps rows moving in and out at the edges during a track change.
        let radius = list.height() / (2.0 * row_height);
        let first = (position - radius - 1.0).floor() as usize;
        let end = ((position + radius + 1.0).ceil() as usize).min(album.tracks.len());
        for (index, track) in album.tracks.iter().enumerate().take(end).skip(first) {
            let offset = index as f32 - position;
            let y = list_center.y + offset * row_height;
            let fade = (1.0 - offset.abs() / radius).clamp(0.0, 1.0).powf(1.45);
            let active = index == current;
            let font_size = if active { 20.0 } else { 16.0 };
            let title_color = if active {
                ACCENT
            } else {
                Color32::from_gray(237)
            };
            let number_color = if active { ACCENT } else { INFO };
            let title_color = title_color.gamma_multiply(fade);
            let number_color = number_color.gamma_multiply(fade);

            paint_row_text(
                &painter,
                &format!("{:02}", index + 1),
                pos2(list.left() + 12.0, y),
                11.0,
                number_color,
                30.0,
            );
            paint_row_text(
                &painter,
                &track.title,
                pos2(title_left, y),
                font_size,
                title_color,
                title_width,
            );
        }
    }

    fn render_favorites(&mut self, ui: &mut Ui, buttons: Rect, album: &Album, playing: TrackId) {
        let button_size = vec2((buttons.width() - FAVORITE_GAP) / 2.0, buttons.height());
        let album_target = FavoriteTarget::Album(playing.album);
        let song_target = FavoriteTarget::Song(playing);
        let album_rect = Rect::from_min_size(buttons.left_top(), button_size);
        let song_rect =
            Rect::from_min_size(buttons.right_top() - vec2(button_size.x, 0.0), button_size);
        let keys = [
            &album.favorite_key,
            &album.tracks[playing.track].favorite_key,
        ];
        let clip = ui.clip_rect();
        let targets = [
            (album_target, album_rect.intersect(clip)),
            (song_target, song_rect.intersect(clip)),
        ];
        // Egui also translates touch into pointer clicks, which cannot identify the input device.
        let taps = ui.input(|input| {
            let mut taps = Vec::new();
            if !input.focused {
                self.favorite_tap = None;
                return taps;
            }
            for event in &input.events {
                if let Some(target) = favorite_touch(&mut self.favorite_tap, event, targets) {
                    taps.push(target);
                }
            }
            taps
        });
        for target in taps {
            let index = usize::from(target == song_target);
            self.favorites.toggle(keys[index]);
        }

        favorite_button(ui, album_rect, "Album", self.favorites.contains(keys[0]));
        favorite_button(ui, song_rect, "Song", self.favorites.contains(keys[1]));
        if let Some(notice) = self.favorites.notice() {
            let painter = ui.painter_at(clip);
            let label = text_line(&painter, notice, pixel_font(10.0), ACCENT, buttons.width());
            let left = buttons.center().x - label.size().x / 2.0;
            painter.galley(pos2(left, buttons.bottom() + 3.0), label, ACCENT);
        }
    }
}

fn favorite_touch(
    pending: &mut Option<FavoriteTap>,
    event: &Event,
    targets: [(FavoriteTarget, Rect); 2],
) -> Option<FavoriteTarget> {
    let Event::Touch {
        device_id,
        id,
        phase,
        pos,
        ..
    } = *event
    else {
        return None;
    };
    let touch = (device_id, id);
    let hit = targets
        .into_iter()
        .find_map(|(target, rect)| rect.contains(pos).then_some(target));
    if phase == TouchPhase::Start {
        if pending.is_none() {
            *pending = hit.map(|target| FavoriteTap {
                touch,
                target,
                start: pos,
            });
        }
        return None;
    }
    let tap = pending.as_ref().filter(|tap| tap.touch == touch)?;
    let inside = hit == Some(tap.target) && pos.distance(tap.start) <= TAP_SLOP;
    let selected = (phase == TouchPhase::End && inside).then_some(tap.target);
    if phase != TouchPhase::Move || !inside {
        *pending = None;
    }
    selected
}

fn favorite_button(ui: &mut Ui, rect: Rect, name: &str, selected: bool) {
    let label = if selected {
        format!("{name} favorited")
    } else {
        format!("Favorite {}", name.to_ascii_lowercase())
    };
    let color = if selected { ACCENT } else { INFO };
    let fill = if selected {
        SURFACE.lerp_to_gamma(ACCENT, 0.12)
    } else {
        SURFACE
    };
    let stroke = if selected { ACCENT } else { BORDER };
    let button = Button::new(pixel(&label).size(11.0).color(color))
        .sense(Sense::hover())
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke))
        .corner_radius(3)
        .min_size(rect.size())
        .truncate();
    ui.put(rect, button).widget_info(|| {
        WidgetInfo::selected(
            WidgetType::Checkbox,
            true,
            selected,
            format!("Favorite {}", name.to_ascii_lowercase()),
        )
    });
}

fn paint_color_wash(painter: &Painter, rect: Rect, [primary, secondary]: [Color32; 2]) {
    let mut wash = Mesh::default();
    wash.colored_vertex(rect.left_top(), BACKGROUND.lerp_to_gamma(primary, 0.10));
    wash.colored_vertex(rect.right_top(), BACKGROUND.lerp_to_gamma(primary, 0.32));
    wash.colored_vertex(rect.right_bottom(), BACKGROUND.lerp_to_gamma(secondary, 0.23));
    wash.colored_vertex(rect.left_bottom(), BACKGROUND);
    wash.add_triangle(0, 1, 2);
    wash.add_triangle(0, 2, 3);
    painter.add(wash);
}

fn paint_row_text(
    painter: &Painter,
    text: &str,
    position: Pos2,
    size: f32,
    color: Color32,
    width: f32,
) {
    let galley = text_line(painter, text, FontId::monospace(size), color, width);
    let at = position - vec2(0.0, galley.size().y / 2.0);
    painter.galley(at, galley, color);
}

fn text_line(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> std::sync::Arc<eframe::egui::Galley> {
    let mut job = LayoutJob::simple_singleline(
        text.replace(['\r', '\n'], " "),
        font,
        color,
    );
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    painter.layout_job(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_favorite_requires_a_tap_on_the_same_item() {
        let album = FavoriteTarget::Album(0);
        let song = FavoriteTarget::Song(TrackId { album: 0, track: 0 });
        let next_song = FavoriteTarget::Song(TrackId { album: 0, track: 1 });
        let album_rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, FAVORITE_HEIGHT));
        let song_rect = album_rect.translate(vec2(100.0 + FAVORITE_GAP, 0.0));
        let song_pos = song_rect.center();
        let targets = [(album, album_rect), (song, song_rect)];
        let after_skip = [(album, album_rect), (next_song, song_rect)];
        let touch = |phase, pos| Event::Touch {
            device_id: TouchDeviceId(0),
            id: TouchId(0),
            phase,
            pos,
            force: None,
        };
        let mut pending = None;
        favorite_touch(&mut pending, &touch(TouchPhase::Start, song_pos), targets);
        let mouse_release = Event::PointerButton {
            pos: song_pos,
            button: eframe::egui::PointerButton::Primary,
            pressed: false,
            modifiers: eframe::egui::Modifiers::NONE,
        };
        assert!(favorite_touch(&mut pending, &mouse_release, targets).is_none());
        assert!(
            favorite_touch(&mut pending, &touch(TouchPhase::End, song_pos), after_skip).is_none()
        );

        favorite_touch(&mut pending, &touch(TouchPhase::Start, song_pos), targets);
        favorite_touch(
            &mut pending,
            &touch(TouchPhase::Move, song_pos + vec2(20.0, 0.0)),
            targets,
        );
        assert!(favorite_touch(&mut pending, &touch(TouchPhase::End, song_pos), targets).is_none());

        favorite_touch(&mut pending, &touch(TouchPhase::Start, song_pos), targets);
        assert!(
            favorite_touch(&mut pending, &touch(TouchPhase::End, song_pos), targets) == Some(song)
        );

        let album_pos = album_rect.center();
        favorite_touch(&mut pending, &touch(TouchPhase::Start, album_pos), targets);
        assert!(
            favorite_touch(&mut pending, &touch(TouchPhase::End, album_pos), after_skip)
                == Some(album)
        );
    }
}
