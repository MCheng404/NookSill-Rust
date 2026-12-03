//! Hover name bubble: text shaping, suffix trimming and placement.

use egui::text::{LayoutJob, TextWrapping};
use nooksill_core::config::Key;

use super::*;

impl Dock {
    /// Draw the hover name, if the pointer rests on a grown icon.
    pub(super) fn paint_hover_bubble(&self, painter: &egui::Painter, p: Proj) {
        // No label while dragging; the ghost already sits under the cursor.
        if self.dragging().is_some() {
            return;
        }
        let Some(hot) = self.hot else { return };
        if !self.cfg.labels || !it_visible(self, hot) {
            return;
        }
        self.paint_bubble(painter, hot, p);
    }

    /// Lay out the name once, cap its width, then draw a rounded bubble.
    ///
    /// All geometry here is in egui logical points; physical window pixels
    /// are converted with `p.k` before placement.
    fn paint_bubble(&self, painter: &egui::Painter, index: usize, p: Proj) {
        let k = p.k;
        let m = &self.metrics;
        let it = &self.items[index];
        let sz = it.cur;
        let strip = self.cfg.get_i32(Key::LABEL_STRIP_EXT) != 0;
        let text = nooksill_core::label::display_name(&it.name, strip);
        let font_pt = self.cfg.get_i32(Key::LABEL_FONT_SIZE) as f32;
        let corner = self.cfg.get_i32(Key::LABEL_CORNER) as f32;
        let pad = self.cfg.get_i32(Key::LABEL_PAD) as f32;
        let max_w = self.cfg.get_i32(Key::LABEL_MAX_WIDTH) as f32;
        let opacity = (self.cfg.get_i32(Key::LABEL_OPACITY).clamp(0, 100) as f32) / 100.0;
        let color = argbc(255, 245, 245, 247);

        // One shaping pass for both measuring and drawing. A positive cap
        // elides with an ellipsis; zero keeps the old unbounded behaviour.
        let mut job =
            LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(font_pt), color);
        if max_w > 0.0 {
            job.wrap = TextWrapping::truncate_at_width(max_w);
        }
        let galley = painter.layout_job(job);
        let w = galley.size().x + 2.0 * pad;
        let h = (font_pt * 2.0 + 4.0).max(1.0);

        let (ix, iy, iw, ih) = layout::map_rect(
            self.cfg.edge,
            self.geom.slot_l[index],
            self.geom.icon_bottom - sz,
            sz,
            sz,
            m.lh as f32,
        );
        // Icon and window are physical; convert before mixing with `w`/`h`.
        let (ix, iy, iw, ih) = ((ix + p.tx) * k, (iy + p.ty) * k, iw * k, ih * k);
        let gap = 8.0;
        let (mut x, mut y) = match self.cfg.edge {
            Edge::Top => (ix + iw / 2.0 - w / 2.0, iy + ih + gap),
            Edge::Left => (ix + iw + 10.0, iy + ih / 2.0 - h / 2.0),
            Edge::Right => (ix - 10.0 - w, iy + ih / 2.0 - h / 2.0),
            Edge::Bottom => (ix + iw / 2.0 - w / 2.0, iy - gap - h),
        };
        let (win_w, win_h) = layout::physical_size(self.cfg.edge, m.lw, m.lh);
        let (win_w, win_h) = (win_w as f32 * k, win_h as f32 * k);
        let margin = 4.0;
        x = x.clamp(margin, (win_w - margin - w).max(margin));
        y = y.clamp(margin, (win_h - margin - h).max(margin));

        let rect = EguiRect::from_min_size(Pos2::new(x, y), egui::vec2(w, h));
        let rad = CornerRadius::same(r8(corner));
        // A soft offset shadow separates the bubble from a bright desktop.
        let shadow = rect.translate(egui::vec2(0.0, 2.0));
        painter.rect_filled(shadow, rad, argbc(48, 0, 0, 0));
        let a = (opacity * 255.0).round() as u8;
        painter.rect_filled(rect, rad, argbc(a, 38, 38, 42));
        painter.rect_stroke(
            rect,
            rad,
            Stroke::new(1.0 * k, argbc(50, 255, 255, 255)),
            StrokeKind::Middle,
        );
        let pos = Align2::CENTER_CENTER
            .align_size_within_rect(galley.size(), rect)
            .min;
        painter.galley(pos, galley, color);
    }
}
