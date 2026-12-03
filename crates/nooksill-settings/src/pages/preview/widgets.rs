//! Widget strip in the live preview, driven by the Extras page keys.

use super::*;

/// Labels in the configured order; the clock mock honours its detail switches.
fn widget_labels(cfg: &Config) -> Vec<&'static str> {
    let clock = (cfg.get_i32(Key::Clock) != 0).then_some(if cfg.get_i32(Key::CLOCK_SEC) != 0 {
        "10:52:30"
    } else {
        "10:52"
    });
    let mut labels: Vec<&'static str> = Vec::new();
    if cfg.get_i32(Key::TRAY_W) != 0 {
        labels.push(nooksill_core::i18n::t("Tray"));
    }
    if cfg.get_i32(Key::RES_MON) != 0 {
        labels.push(nooksill_core::i18n::t("CPU"));
    }
    if cfg.get_i32(Key::CTRL_CENTER) != 0 {
        labels.push("≡");
    }
    if cfg.get_i32(Key::TOOL_W) != 0 {
        labels.push(nooksill_core::i18n::t("Tools"));
    }
    if cfg.get_i32(Key::IME_W) != 0 {
        labels.push(nooksill_core::i18n::t("IME"));
    }
    if cfg.get_i32(Key::DESK_W) != 0 {
        labels.push(nooksill_core::i18n::t("Desktop"));
    }
    if cfg.get_i32(Key::W_ORDER) == 0 {
        if let Some(c) = clock {
            labels.insert(0, c);
        }
    } else if let Some(c) = clock {
        labels.push(c);
    }
    labels
}

/// Cards laid out as one centred strip; never wider than the canvas.
fn widget_cards(canvas: Rect, labels: &[&str]) -> Vec<Rect> {
    let gap = 8.0;
    let h = (canvas.height() * 0.54).clamp(18.0, 56.0);
    let widths: Vec<f32> = labels
        .iter()
        .map(|s| s.chars().count() as f32 * 8.0 + 22.0)
        .collect();
    let total = widths.iter().sum::<f32>() + gap * labels.len().saturating_sub(1) as f32;
    let avail = (canvas.width() - 2.0 * INSET - 8.0).max(1.0);
    let shrink = (avail / total).min(1.0);
    let mut x = canvas.center().x - total * shrink * 0.5;
    let y = canvas.center().y - h * 0.5;
    widths
        .into_iter()
        .map(|w| {
            let r = Rect::from_min_size(egui::pos2(x, y), egui::vec2(w * shrink, h));
            x += w * shrink + gap;
            r
        })
        .collect()
}

/// Draws the enabled widgets as the whole Extras preview, without a Dock bar.
pub(super) fn paint_widgets(painter: &egui::Painter, cfg: &Config, dark: bool, canvas: Rect) {
    let labels = widget_labels(cfg);
    if labels.is_empty() {
        return;
    }
    let cards = widget_cards(canvas, &labels);
    let fill = custom_or(
        cfg.get_i32(if dark { Key::W_FILL_D } else { Key::W_FILL_L }),
        if dark { (38, 40, 48) } else { (240, 242, 248) },
    );
    let t = nooksill_core::theme::tokens(dark);
    let ink = Color32::from_rgb(t.ink[0], t.ink[1], t.ink[2]);
    let font = 12.0 * (cards[0].height() / 56.0).clamp(0.55, 1.0);
    for (label, card) in labels.iter().zip(cards) {
        painter.rect_filled(
            card,
            CornerRadius::same((card.height() * 0.24).round().clamp(2.0, 255.0) as u8),
            Color32::from_rgb(fill.0, fill.1, fill.2),
        );
        painter.text(
            card.center(),
            Align2::CENTER_CENTER,
            *label,
            FontId::proportional(font),
            ink,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_fit_the_canvas_and_keep_their_order() {
        let canvas = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 126.0));
        let labels = ["10:52", "Tray", "CPU", "Tools", "IME", "Desktop"];
        let cards = widget_cards(canvas, &labels);
        assert_eq!(cards.len(), labels.len());
        for card in &cards {
            assert!(card.left() >= canvas.left() + 4.0);
            assert!(card.right() <= canvas.right() - 4.0);
            assert!(card.top() >= canvas.top());
            assert!(card.bottom() <= canvas.bottom());
        }
        for pair in cards.windows(2) {
            assert!(pair[1].left() > pair[0].left());
        }
    }
}
