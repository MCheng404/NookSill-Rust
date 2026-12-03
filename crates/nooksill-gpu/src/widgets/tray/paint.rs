//! Painting for the unified tray panel: one list or grid for both sources.

use super::*;

/// Shorten a tooltip to two short lines without splitting a word needlessly.
fn wrap_label(label: &str) -> [String; 2] {
    let clean: String = label
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .chars()
        .collect();
    if clean.chars().count() <= 22 {
        return [clean, String::new()];
    }
    let chars: Vec<char> = clean.chars().collect();
    let mut cut = 22;
    for i in (10..=22).rev() {
        if chars[i - 1].is_whitespace() {
            cut = i;
            break;
        }
    }
    [
        chars[..cut].iter().collect(),
        chars[cut..].iter().take(22).collect(),
    ]
}

/// Paint the panel and return the rects used by hit testing.
#[expect(
    clippy::too_many_arguments,
    reason = "painter inputs are explicit so the panel keeps no hidden state"
)]
pub(super) fn draw_panel(
    ui: &mut egui::Ui,
    dark: bool,
    backdrop: Option<crate::frost::Backdrop>,
    icons: &[TrayUiIcon],
    apps: &[TaskbarApp],
    apps_layout: nooksill_core::config::TrayAppsLayout,
    plan: PanelPlan,
    scroll_row: usize,
    textures: &HashMap<usize, egui::TextureHandle>,
    hover: Option<TrayCmd>,
    loading: bool,
    error: Option<&str>,
) -> Hits {
    let rect = ui.max_rect();
    let painter = ui.painter().clone();
    let style = PanelStyle::current(dark, backdrop.is_some());
    style.paint_frame(&painter, rect);
    let (ink, sub) = (style.ink(), style.ink_sub());

    let x0 = rect.left() + PANEL_PAD;
    let y0 = rect.top() + PANEL_PAD;

    let total = item_count(icons.len(), apps.len());
    let cols = plan.cols;
    let cell_h = item_cell_h(apps_layout);
    let first = clamp_scroll(scroll_row, total, plan);
    let visible = plan.cells;
    let scrollable = plan.scrollable;
    let list_w = if cols == 1 {
        rect.width() - 2.0 * PANEL_PAD
    } else {
        (rect.width() - 2.0 * PANEL_PAD - (cols - 1) as f32 * GAP) / cols as f32
    };
    let cell_w = if matches!(apps_layout, nooksill_core::config::TrayAppsLayout::List) {
        list_w - 2.0 * PANEL_PAD - if scrollable { SCROLL_W + GAP } else { 0.0 }
    } else {
        (rect.width() - 2.0 * PANEL_PAD - (cols - 1) as f32 * GAP) / cols as f32
    };
    let grid_top = y0 + HEADER_H;
    let mut hits = Hits::default();

    if loading {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "•••",
            FontId::proportional(20.0),
            sub,
        );
    }
    if let Some(err) = error {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            err,
            FontId::proportional(12.0),
            sub,
        );
    }

    for offset in 0..visible {
        let i = first + offset;
        if i >= total {
            break;
        }
        let (col, row) = if matches!(apps_layout, nooksill_core::config::TrayAppsLayout::List) {
            (offset / plan.rows, offset % plan.rows)
        } else {
            (offset % cols, offset / cols)
        };
        let x = if matches!(apps_layout, nooksill_core::config::TrayAppsLayout::List) {
            x0 + col as f32 * (list_w + GAP)
        } else {
            x0 + col as f32 * (cell_w + GAP)
        };
        let cell = EguiRect::from_min_size(
            egui::pos2(x, grid_top + row as f32 * cell_h),
            egui::vec2(cell_w, cell_h - GAP),
        );
        hits.cells.push((cell, TrayCmd::Activate(i)));
        if hover == Some(TrayCmd::Activate(i)) {
            style.paint_glass(&painter, cell, 12.0, backdrop, true);
        }
        let is_app = i >= icons.len();
        let label = if is_app {
            apps[i - icons.len()].display_label().to_owned()
        } else {
            icons[i].label.clone()
        };
        let icon_side = match apps_layout {
            nooksill_core::config::TrayAppsLayout::List => LIST_ICON,
            nooksill_core::config::TrayAppsLayout::Grid => 32.0,
        };
        let dst = if cols == 1 {
            EguiRect::from_min_size(
                egui::pos2(cell.left() + 5.0, cell.center().y - icon_side / 2.0),
                egui::vec2(icon_side, icon_side),
            )
        } else {
            EguiRect::from_min_size(
                egui::pos2(cell.center().x - icon_side / 2.0, cell.top() + 7.0),
                egui::vec2(icon_side, icon_side),
            )
        };
        if let Some(tex) = textures.get(&i) {
            painter.image(
                tex.id(),
                dst,
                EguiRect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            painter.text(
                dst.center(),
                Align2::CENTER_CENTER,
                "?",
                FontId::proportional(18.0),
                sub,
            );
        }
        let label = if cols == 1 {
            first_line(&label).to_owned()
        } else {
            label
        };
        let [first, second] = wrap_label(&label);
        let text_at = if cols == 1 {
            egui::pos2(cell.left() + 36.0, cell.center().y - 7.0)
        } else {
            egui::pos2(cell.center().x, cell.bottom() - 26.0)
        };
        let align = if cols == 1 {
            Align2::LEFT_TOP
        } else {
            Align2::CENTER_TOP
        };
        // Labels are user data: clip to the cell instead of painting over the
        // neighbouring icon or the scroll bar.
        let label_w = if cols == 1 {
            cell.width() - 40.0
        } else {
            cell.width() - 8.0
        };
        crate::text::draw_truncated(&painter, text_at, align, &first, label_w, 10.5, ink);
        if !second.is_empty() && cols != 1 {
            crate::text::draw_truncated(
                &painter,
                egui::pos2(cell.center().x, cell.bottom() - 13.0),
                Align2::CENTER_TOP,
                &second,
                label_w,
                10.5,
                ink,
            );
        }
    }

    if scrollable {
        let track = EguiRect::from_min_size(
            egui::pos2(rect.right() - PANEL_PAD - SCROLL_W, grid_top),
            egui::vec2(SCROLL_W, visible as f32 * cell_h - GAP),
        );
        let ratio = visible as f32 / total.max(1) as f32;
        let thumb_h = (track.height() * ratio).clamp(24.0, track.height());
        let max_first = total.saturating_sub(visible);
        let travel = (track.height() - thumb_h).max(0.0);
        let t = if max_first == 0 {
            0.0
        } else {
            first as f32 / max_first as f32
        };
        let thumb = EguiRect::from_min_size(
            egui::pos2(track.left(), track.top() + travel * t),
            egui::vec2(SCROLL_W, thumb_h),
        );
        let track_color = sub.gamma_multiply(0.16);
        let thumb_color = sub.gamma_multiply(0.52);
        painter.rect_filled(track, 3.0, track_color);
        painter.rect_filled(thumb, 3.0, thumb_color);
        hits.scrollbar = Some(ScrollBar {
            track,
            thumb,
            max_first,
        });
    } else if total > visible {
        painter.text(
            egui::pos2(rect.center().x, rect.bottom() - PANEL_PAD - 7.0),
            Align2::CENTER_CENTER,
            format!("+{}", total - visible),
            FontId::proportional(11.0),
            sub,
        );
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_labels_stay_on_one_line() {
        assert_eq!(
            wrap_label("MiniDock"),
            ["MiniDock".to_owned(), String::new()]
        );
    }

    #[test]
    fn long_labels_break_at_a_word_boundary() {
        let lines = wrap_label("Auto Dark Mode for Windows Eleven");
        assert!(!lines[0].is_empty() && !lines[1].is_empty());
        assert!(lines[0].chars().count() <= 22);
    }
}
