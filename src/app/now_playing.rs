use std::time::{Duration, Instant};

use eframe::egui::text::LayoutJob;
use eframe::egui::{
    Color32, FontId, Mesh, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
    WidgetType, pos2, vec2,
};

use super::{
    ACCENT, BACKGROUND, BORDER, INFO, PANEL_MARGIN, SURFACE, paint_album_cover, paint_bold_pixel,
    pixel_font,
};
use crate::artwork::AlbumCover;
use crate::favorites::Favorites;
use crate::library::{Album, Library};
use crate::player::{Playing, TrackId};

const SLIDE_DURATION: Duration = Duration::from_millis(420);
const FAVORITE_HEIGHT: f32 = 34.0;
const FAVORITE_GAP: f32 = 6.0;

pub(super) struct NowPlaying {
    motion: Option<TrackMotion>,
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
        Self { motion: None }
    }

    pub(super) fn reset(&mut self) {
        self.motion = None;
    }

    pub(super) fn render(
        &mut self,
        ui: &mut Ui,
        library: &Library,
        playing: Option<&Playing>,
        cover: Option<&AlbumCover>,
        favorites: &mut Favorites,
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
        paint_bold_pixel(
            &metadata,
            pos2(title_left, artist_top),
            artist,
            artist_color,
        );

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
        let notice_height = favorites.notice().map_or(0.0, |_| 18.0);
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
        render_favorites(ui, buttons, album, current, favorites);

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
}

fn render_favorites(
    ui: &Ui,
    buttons: Rect,
    album: &Album,
    track: usize,
    favorites: &mut Favorites,
) {
    let button_size = vec2((buttons.width() - FAVORITE_GAP) / 2.0, buttons.height());
    let album_rect = Rect::from_min_size(buttons.left_top(), button_size);
    let song_rect =
        Rect::from_min_size(buttons.right_top() - vec2(button_size.x, 0.0), button_size);
    favorite_button(
        ui,
        album_rect,
        favorites,
        &album.favorite_key,
        "Favourite album",
        "Good album",
    );
    favorite_button(
        ui,
        song_rect,
        favorites,
        &album.tracks[track].favorite_key,
        "Favorite song",
        "Song favorited",
    );
    if let Some(notice) = favorites.notice() {
        let painter = ui.painter();
        let label = text_line(painter, notice, pixel_font(10.0), ACCENT, buttons.width());
        let left = buttons.center().x - label.size().x / 2.0;
        painter.galley(pos2(left, buttons.bottom() + 3.0), label, ACCENT);
    }
}

fn favorite_button(
    ui: &Ui,
    rect: Rect,
    favorites: &mut Favorites,
    key: &str,
    label: &str,
    selected_label: &str,
) {
    // Key the click target to the item so a track change mid-tap can't save the new song.
    let response = ui.interact(
        rect,
        ui.make_persistent_id(("favorite", key)),
        Sense::click(),
    );
    if response.clicked() {
        favorites.toggle(key);
    }

    let selected = favorites.contains(key);
    let label = if selected { selected_label } else { label };
    let color = if selected { BACKGROUND } else { INFO };
    let fill = if selected { ACCENT } else { SURFACE };
    let stroke = if response.hovered() || response.has_focus() {
        INFO
    } else if selected {
        ACCENT
    } else {
        BORDER
    };
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), selected, label)
    });
    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        3,
        fill,
        Stroke::new(1.0_f32, stroke),
        StrokeKind::Inside,
    );
    let text = text_line(
        &painter,
        label,
        pixel_font(11.0),
        color,
        (rect.width() - 8.0).max(1.0),
    );
    painter.galley(rect.center() - text.size() / 2.0, text, color);
}

fn paint_color_wash(painter: &Painter, rect: Rect, [primary, secondary]: [Color32; 2]) {
    let mut wash = Mesh::default();
    wash.colored_vertex(rect.left_top(), BACKGROUND.lerp_to_gamma(primary, 0.10));
    wash.colored_vertex(rect.right_top(), BACKGROUND.lerp_to_gamma(primary, 0.32));
    wash.colored_vertex(
        rect.right_bottom(),
        BACKGROUND.lerp_to_gamma(secondary, 0.23),
    );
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
    let mut job = LayoutJob::simple_singleline(text.replace(['\r', '\n'], " "), font, color);
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    painter.layout_job(job)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{
        CentralPanel, Context, Event, FontDefinitions, Modifiers, PointerButton, RawInput, Shape,
        TouchDeviceId, TouchId, TouchPhase,
    };
    use std::{env, fs};

    #[test]
    fn favorite_buttons_toggle_by_click_and_touch() -> std::io::Result<()> {
        let fixture =
            env::temp_dir().join(format!("deckzoid-favorite-buttons-{}", std::process::id()));
        fs::create_dir(&fixture)?;
        fs::File::create(fixture.join("Track 1.flac"))?;
        fs::File::create(fixture.join("Track 2.flac"))?;
        let library = Library::scan(&fixture)?;
        let album = &library.albums[0];
        let mut favorites = Favorites::for_test(fixture.join("favorites"));
        let mut now_playing = NowPlaying::new();
        let context = Context::default();
        let mut fonts = FontDefinitions::default();
        fonts.font_data.insert(
            "Geist Pixel".into(),
            eframe::egui::FontData::from_static(include_bytes!(
                "../../assets/fonts/GeistPixel-Square.ttf"
            ))
            .into(),
        );
        fonts
            .families
            .insert(pixel_font(11.0).family, vec!["Geist Pixel".into()]);
        context.set_fonts(fonts);

        let mut render = |track: usize, events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640.0, 400.0))),
                events,
                ..Default::default()
            };
            let song = &album.tracks[track];
            let playing = Playing {
                id: TrackId { album: 0, track },
                title: song.title.clone().into(),
                artist: song.artist.clone().into(),
                slot: track,
                paused: false,
                position: Duration::ZERO,
                duration: None,
            };
            let keys = [&album.favorite_key, &song.favorite_key];
            let mut centers = [Pos2::ZERO; 2];
            let frame = context.run(input, |context| {
                CentralPanel::default().show(context, |ui| {
                    now_playing.render(ui, &library, Some(&playing), None, &mut favorites);
                    centers = keys.map(|key| {
                        context
                            .read_response(ui.make_persistent_id(("favorite", key)))
                            .unwrap()
                            .rect
                            .center()
                    });
                });
            });
            (frame, centers, keys.map(|key| favorites.contains(key)))
        };
        let pointer = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let touch = |pos, phase| Event::Touch {
            device_id: TouchDeviceId(0),
            id: TouchId(0),
            phase,
            pos,
            force: None,
        };

        let (initial, [album_pos, song_pos], saved) = render(0, vec![]);
        assert_eq!(saved, [false, false]);
        assert_button(&initial.shapes, album_pos, "Favourite album", SURFACE, INFO);
        assert_button(&initial.shapes, song_pos, "Favorite song", SURFACE, INFO);

        for (index, pos, label, selected_label) in [
            (0, album_pos, "Favourite album", "Good album"),
            (1, song_pos, "Favorite song", "Song favorited"),
        ] {
            // Steam may deliver a touchscreen tap as a pointer click, just like a mouse.
            render(0, vec![Event::PointerMoved(pos), pointer(pos, true)]);
            let (selected, _, saved) = render(0, vec![pointer(pos, false)]);
            assert_eq!(saved, [index == 0, index == 1]);
            assert_button(&selected.shapes, pos, selected_label, ACCENT, BACKGROUND);

            // The native backend emits both touch and pointer events for a single tap.
            render(
                0,
                vec![
                    touch(pos, TouchPhase::Start),
                    Event::PointerMoved(pos),
                    pointer(pos, true),
                ],
            );
            let (cleared, _, saved) = render(
                0,
                vec![
                    touch(pos, TouchPhase::End),
                    pointer(pos, false),
                    Event::PointerGone,
                ],
            );
            assert_eq!(saved, [false, false]);
            assert_button(&cleared.shapes, pos, label, SURFACE, INFO);
        }

        render(
            0,
            vec![Event::PointerMoved(song_pos), pointer(song_pos, true)],
        );
        let (_, _, saved) = render(1, vec![pointer(song_pos, false)]);
        assert_eq!(
            saved,
            [false, false],
            "a track change must cancel the song click"
        );
        let (_, _, saved) = render(0, vec![]);
        assert_eq!(saved, [false, false]);

        fs::remove_dir_all(fixture)
    }

    fn assert_button(
        shapes: &[eframe::egui::epaint::ClippedShape],
        center: Pos2,
        label: &str,
        fill: Color32,
        text_color: Color32,
    ) {
        assert!(
            shapes.iter().any(|shape| matches!(
                &shape.shape, Shape::Text(text)
                    if text.galley.text() == label && text.galley.job.sections[0].format.color == text_color
            )),
            "expected {label:?} with text color {text_color:?}"
        );
        assert!(
            shapes.iter().any(|shape| matches!(
                &shape.shape, Shape::Rect(rect) if rect.rect.contains(center) && rect.fill == fill
            )),
            "expected {label:?} with fill {fill:?}"
        );
    }
}
