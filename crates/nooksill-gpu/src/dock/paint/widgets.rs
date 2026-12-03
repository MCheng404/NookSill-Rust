//! Widget strip card plate: capsule, background, opacity, ink and radius.

use super::*;

impl Dock {
    /// Shared capsule for the widget strip.
    ///
    /// Spans the first to the last member; the gaps stay inside the capsule.
    pub(in crate::dock) fn paint_widget_capsule(
        &self,
        painter: &egui::Painter,
        p: Proj,
        dark: bool,
    ) {
        if !self.widgets_merged() {
            return;
        }
        let m = &self.metrics;
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        for i in 0..m.widgets.len {
            let Some(left) = m
                .widgets
                .left_of(i, self.geom.bar_l, self.geom.bar_w, m.gap)
            else {
                continue;
            };
            let Some((_, w)) = m.widgets.items.get(i).copied().flatten() else {
                continue;
            };
            lo = lo.min(left);
            hi = hi.max(left + w as f32);
        }
        if hi <= lo {
            return;
        }
        let c = self.map(lo, self.geom.bar_top, hi - lo, m.bar_h, p);
        self.paint_bar(
            painter,
            c,
            self.card_radius(p),
            dark,
            self.widget_opacity(),
            p,
        );
    }

    /// Card background. Does nothing in merged mode; the capsule covers it.
    pub(in crate::dock) fn paint_card_bg(
        &self,
        painter: &egui::Painter,
        c: EguiRect,
        dark: bool,
        p: Proj,
    ) {
        if self.widgets_merged() {
            return;
        }
        self.paint_bar(
            painter,
            c,
            self.card_radius(p),
            dark,
            self.widget_opacity(),
            p,
        );
    }

    /// Card background opacity override; `None` follows the bar.
    ///
    /// `WOpOn` gives the strip its own opacity; otherwise `WidgetOpacity`
    /// (0 = follow the bar) is the only override.
    pub(in crate::dock) fn widget_opacity(&self) -> Option<f32> {
        if self.cfg.get_i32(Key::W_OP_ON) != 0 {
            let v = self.cfg.get_i32(Key::W_OP).clamp(20, 100);
            return Some(v as f32 / 100.0);
        }
        let v = self.cfg.get_i32(Key::WIDGET_OPACITY);
        (v > 0).then(|| v as f32 / 100.0)
    }

    /// Widget glyph and primary-text colour.
    ///
    /// `WFillL` / `WFillD` override the built-in ink per theme; `-1` keeps it.
    pub(in crate::dock) fn widget_ink(&self, dark: bool) -> Color32 {
        let v = if dark {
            self.cfg.get_i32(Key::W_FILL_D)
        } else {
            self.cfg.get_i32(Key::W_FILL_L)
        };
        if v >= 0 {
            let u = v as u32;
            Color32::from_rgba_unmultiplied(
                (u >> 16) as u8,
                ((u >> 8) & 0xff) as u8,
                (u & 0xff) as u8,
                255,
            )
        } else {
            WidgetStyle::ink(dark)
        }
    }

    /// Card radius; `0` follows the bar. Capped at half the bar height.
    pub(in crate::dock) fn card_radius(&self, p: Proj) -> f32 {
        let v = self.cfg.get_i32(Key::WIDGET_RADIUS);
        if v <= 0 {
            return self.bar_radius(p);
        }
        self.pxf(v).min(self.metrics.bar_h / 2.0) * p.k
    }
}
