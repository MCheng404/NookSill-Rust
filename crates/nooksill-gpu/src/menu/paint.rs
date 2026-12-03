//! Menu colours, painting and text measurement.

use super::*;
use nooksill_core::theme;

/// Menu palette. Text, lines and danger come from the shared tokens; only the
/// menu surface is a component token, one step above the panel sheet.
pub(super) struct Colors {
    bg: Color32,
    border: Color32,
    ink: Color32,
    danger: Color32,
    hover: Color32,
    sep: Color32,
}

impl Colors {
    fn for_theme(dark: bool) -> Self {
        let t = theme::tokens(dark);
        let rgba = |c: [u8; 3], a: u8| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a);
        let sheet = if dark { [30, 30, 34] } else { [250, 250, 252] };
        Self {
            bg: rgba(sheet, if dark { 244 } else { 248 }),
            border: rgba(t.line, t.line_alpha - 4),
            ink: Color32::from_rgb(t.ink[0], t.ink[1], t.ink[2]),
            danger: crate::widgets::style::danger(),
            hover: rgba(t.line, t.hover_alpha),
            sep: rgba(t.line, t.hover_alpha),
        }
    }
}

impl Menu {
    /// Paints in the `ui` logical space; (0,0) is the menu window origin.
    ///
    /// The size must match [`Menu::logical_size`] and [`Menu::hit`] exactly,
    /// or the menu is drawn where it is not clickable.
    pub fn paint(&self, ui: &egui::Ui, dark: bool, frost: bool, opacity: f32) {
        let (w, h) = self.logical_size();
        let c = Colors::for_theme(dark);
        let painter = ui.painter();
        let rect = EguiRect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let radius = CornerRadius::same(RADIUS as u8);
        let op = opacity.clamp(0.2, 1.0);
        let bg = if frost {
            with_alpha(crate::frost::panel_bg(dark, true), op)
        } else {
            with_alpha(c.bg, op)
        };

        painter.rect_filled(rect, radius, bg);
        painter.rect_stroke(rect, radius, Stroke::new(1.0, c.border), StrokeKind::Inside);

        let mut top = PAD_Y;
        let gutter = self.gutter();
        for (i, e) in self.entries.iter().enumerate() {
            if self.hover == Some(i) {
                let hr = EguiRect::from_min_size(egui::pos2(4.0, top), egui::vec2(w - 8.0, ITEM_H));
                painter.rect_filled(hr, CornerRadius::same(6), c.hover);
            }
            if e.checked {
                // The tick is drawn, not typed: U+2713 lives in Dingbats and
                // is missing from our font, which would render a tofu box.
                let cy = top + ITEM_H / 2.0;
                let x0 = PAD_X + 2.0;
                painter.line_segment(
                    [egui::pos2(x0, cy), egui::pos2(x0 + 4.0, cy + 4.0)],
                    Stroke::new(1.6, c.ink),
                );
                painter.line_segment(
                    [
                        egui::pos2(x0 + 4.0, cy + 4.0),
                        egui::pos2(x0 + 11.0, cy - 4.5),
                    ],
                    Stroke::new(1.6, c.ink),
                );
            }
            // `logical_size` only estimates widths; clip to the real window
            // so a long title is elided instead of painting past the border.
            crate::text::draw_truncated(
                painter,
                egui::pos2(PAD_X + gutter, top + ITEM_H / 2.0),
                Align2::LEFT_CENTER,
                &e.label,
                w - PAD_X * 2.0 - gutter - 4.0,
                13.0,
                if e.danger { c.danger } else { c.ink },
            );
            top += ITEM_H;
            if e.sep_after {
                let y = top + SEP_H / 2.0;
                painter.line_segment(
                    [egui::pos2(PAD_X, y), egui::pos2(w - PAD_X, y)],
                    Stroke::new(1.0, c.sep),
                );
                top += SEP_H;
            }
        }
    }
}

/// Estimates the pixel width of one label at `FontId::proportional(13.0)`.
///
/// Approximate on purpose: exact measurement needs a font handle, and this
/// must stay runnable in unit tests.
pub(super) fn estimate_width(s: &str) -> f32 {
    let mut w = 0.0;
    for c in s.chars() {
        // CJK and full-width characters are 13 px, the rest 7 px; the menus
        // mix Latin and CJK labels.
        w += if (c as u32) >= 0x2E80 { 13.0 } else { 7.0 };
    }
    w
}

/// Scales a premultiplied colour's alpha and channels together.
///
/// `Color32` stores premultiplied sRGBA; scaling only alpha would lighten the
/// premultiplied RGB and wash the panel out.
fn with_alpha(c: Color32, op: f32) -> Color32 {
    let k = op.clamp(0.0, 1.0);
    Color32::from_rgba_premultiplied(
        (c.r() as f32 * k).round() as u8,
        (c.g() as f32 * k).round() as u8,
        (c.b() as f32 * k).round() as u8,
        (c.a() as f32 * k).round() as u8,
    )
}
