use std::time::{Duration, Instant};

use eframe::egui::text::LayoutJob;
use eframe::egui::{
    Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2, pos2,
    vec2,
};

use super::{ACCENT, BORDER, INFO, SURFACE, paint_album_cover, sans_font};
use crate::library::Library;
use crate::player::{Playing, TrackId};

const SLIDE_DURATION: Duration = Duration::from_millis(420);

#[derive(Default)]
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
    pub(super) fn reset(&mut self) {
        self.motion = None;
    }

    pub(super) fn render(
        &mut self,
        ui: &mut Ui,
        library: &Library,
        playing: Option<&Playing>,
        cover: Option<&TextureHandle>,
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
        let center = space.center();
        let content_width = space.width().min(900.0);
        let gap = content_width * 0.055;
        let cover_side = (content_width * 0.34).min(space.height() * 0.60);
        let list_width = content_width - gap - cover_side;
        let left = center.x - content_width / 2.0;
        let list_center = pos2(left + list_width / 2.0, center.y);
        let inset = (space.height() * 0.12).clamp(38.0, 64.0);
        let list = Rect::from_center_size(
            list_center,
            vec2(list_width, (space.height() - inset * 2.0).max(1.0)),
        );
        let row_height = (list.height() / 9.0).clamp(30.0, 46.0);
        let title_left = list.left() + 44.0;
        let title_width = (list_width - 58.0).max(1.0);

        let artwork = Rect::from_min_size(
            pos2(list.right() + gap, center.y - cover_side / 2.0),
            Vec2::splat(cover_side),
        );
        let cover_painter = ui.painter_at(artwork);
        cover_painter.rect_filled(artwork, 0, SURFACE);
        paint_album_cover(&cover_painter, artwork.shrink(2.0), cover);
        cover_painter.rect_stroke(artwork, 0, Stroke::new(1.0_f32, BORDER), StrokeKind::Inside);

        let metadata = ui.painter_at(space);
        let title = text_line(
            &metadata,
            &album.title,
            sans_font(17.0),
            Color32::from_gray(237),
            title_width,
        );
        let artist = text_line(
            &metadata,
            &album.tracks[current].artist,
            sans_font(11.0),
            INFO,
            title_width,
        );
        metadata.galley(pos2(title_left, space.top() + 2.0), title, Color32::WHITE);
        metadata.galley(pos2(title_left, space.top() + 23.0), artist, INFO);

        let painter = ui.painter_at(list);
        let highlight = Rect::from_center_size(list_center, vec2(list_width, row_height - 5.0));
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
            let y = center.y + offset * row_height;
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
