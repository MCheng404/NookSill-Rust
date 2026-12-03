//! The timer panel painter and its hit layout.

use super::*;

/// State of the todo input field.
///
/// The three fields travel together, otherwise `draw_panel` would take more
/// than 7 arguments.
#[derive(Copy, Clone, Debug)]
pub(super) struct Input<'a> {
    /// Whether the field is in typing mode.
    pub(super) typing: bool,
    /// Committed text.
    pub(super) typed: &'a str,
    /// Pinyin currently being composed.
    pub(super) composing: &'a str,
    /// The countdown just reached zero; show the badge instead of the count.
    pub(super) alarm: bool,
}

/// Paints the panel and returns the frame's hit rects.
pub(super) fn draw_panel(
    ui: &mut egui::Ui,
    dark: bool,
    backdrop: Option<crate::frost::Backdrop>,
    state: &ToolState,
    now_ms: i64,
    hover: Option<egui::Pos2>,
    input: Input<'_>,
) -> Hits {
    let rect = ui.max_rect();
    let painter = ui.painter();
    // Shared panel style. The old code passed `argbc(a,r,g,b)` as if it were
    // RGBA here, which gave bright pink in dark mode and red at alpha 34 in
    // light mode, so the text was unreadable.
    let style = PanelStyle::current(dark, backdrop.is_some());
    style.paint_frame(painter, rect);
    let (tc, sub) = (style.ink(), style.ink_sub());
    let accent = crate::widgets::style::accent().unwrap_or(ui.visuals().selection.bg_fill);
    // Secondary pill fill; the glass surfaces go through `paint_glass`.
    let pill = style.card();

    let pad = 16.0;
    let mut hits = Hits::default();
    let x0 = rect.left() + pad;
    let w = rect.width() - 2.0 * pad;

    // Title
    painter.text(
        egui::pos2(rect.left() + pad, rect.top() + pad),
        Align2::LEFT_TOP,
        nooksill_core::i18n::t("Timer · To-do"),
        FontId::proportional(16.0),
        tc,
    );
    if input.alarm {
        painter.text(
            egui::pos2(rect.right() - pad, rect.top() + pad),
            Align2::RIGHT_TOP,
            nooksill_core::i18n::t("Time's up"),
            FontId::proportional(12.0),
            accent,
        );
    }

    // Mode segments (countdown / stopwatch)
    let sy = rect.top() + pad + 28.0;
    for (i, mode) in [ToolMode::Countdown, ToolMode::Stopwatch]
        .iter()
        .enumerate()
    {
        let r =
            EguiRect::from_min_size(egui::pos2(x0 + i as f32 * 68.0, sy), egui::vec2(64.0, 26.0));
        hits.mode[i] = r;
        let active = state.mode == *mode;
        if active {
            style.paint_glass_accent(painter, r, f32::from(PanelStyle::R_CARD), backdrop, accent);
        } else {
            style.paint_glass(painter, r, f32::from(PanelStyle::R_CARD), backdrop, false);
        }
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            mode.title(),
            FontId::proportional(12.0),
            if active { Color32::WHITE } else { sub },
        );
    }

    // Big number
    let big_y = sy + 34.0;
    painter.text(
        egui::pos2(x0, big_y),
        Align2::LEFT_TOP,
        format_ms(state.display_ms(now_ms), state.mode),
        // Monospace keeps the digits from shifting as they tick.
        FontId::monospace(44.0),
        tc,
    );

    // Four buttons: start/pause, reset, -1 min, +1 min
    let by = big_y + 62.0;
    let bw = (w - 8.0) / 2.0;
    let labels = [
        if state.running {
            nooksill_core::i18n::t("Pause")
        } else {
            nooksill_core::i18n::t("Start")
        },
        nooksill_core::i18n::t("Reset"),
        nooksill_core::i18n::t("− 1 minute"),
        nooksill_core::i18n::t("+ 1 minute"),
    ];
    // The stopwatch hides the two minute buttons: they only move a countdown.
    let action_rows = if state.mode == ToolMode::Countdown {
        2
    } else {
        1
    };
    for (i, label) in labels.iter().take(action_rows * 2).enumerate() {
        let col = i % 2;
        let row = i / 2;
        let r = EguiRect::from_min_size(
            egui::pos2(x0 + col as f32 * (bw + 8.0), by + row as f32 * 42.0),
            egui::vec2(bw, 34.0),
        );
        hits.action[i] = r;
        // Only start/pause uses the accent color, the rest are secondary.
        let hovered = hover == Some(r.center()) || hover.is_some_and(|p| r.contains(p));
        if i == 0 {
            style.paint_glass_accent(painter, r, f32::from(PanelStyle::R_FIELD), backdrop, accent);
        } else {
            style.paint_glass(
                painter,
                r,
                f32::from(PanelStyle::R_FIELD),
                backdrop,
                hovered,
            );
        }
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            *label,
            FontId::proportional(13.0),
            if i == 0 { Color32::WHITE } else { tc },
        );
    }

    // Todo list
    let mut ty = by + 42.0 * action_rows as f32 + 12.0;
    painter.text(
        egui::pos2(x0, ty),
        Align2::LEFT_TOP,
        nooksill_core::i18n::t("To-do list"),
        FontId::proportional(13.0),
        tc,
    );
    ty += 22.0;

    for todo in &state.todos {
        let r = EguiRect::from_min_size(egui::pos2(x0, ty), egui::vec2(w, 24.0));
        hits.todos.push(r);
        let del = EguiRect::from_min_size(egui::pos2(r.right() - 24.0, ty), egui::vec2(24.0, 24.0));
        hits.deletes.push(del);
        if hover.is_some_and(|p| r.contains(p)) {
            style.paint_glass(painter, r, f32::from(PanelStyle::R_SMALL), backdrop, true);
        }
        // Checkbox
        let box_rect =
            EguiRect::from_min_size(egui::pos2(x0 + 2.0, ty + 6.0), egui::vec2(12.0, 12.0));
        painter.rect_filled(
            box_rect,
            CornerRadius::same(PanelStyle::R_SMALL),
            if todo.done { accent } else { pill },
        );
        if todo.done {
            // The check mark is drawn from segments, not a character: the
            // bundled font has no check glyph and would render a tofu box.
            check_mark(painter, box_rect.center(), 3.0, Color32::WHITE);
        }
        crate::text::draw_truncated(
            painter,
            egui::pos2(x0 + 22.0, ty + 4.0),
            Align2::LEFT_TOP,
            &todo.text,
            w - 48.0,
            12.0,
            if todo.done { sub } else { tc },
        );
        // Same for the delete symbol: the cross glyph is missing too.
        cross_mark(painter, del.center(), 3.0, sub);
        ty += 25.0;
    }

    // Add row / input field
    let add = EguiRect::from_min_size(egui::pos2(x0, ty), egui::vec2(w, 24.0));
    hits.add = add;
    if input.typing {
        style.paint_glass(painter, add, add.height() * 0.5, backdrop, false);
        // Committed text plus the pinyin being composed. The pinyin gets an
        // underline so the user sees it is still in the IME and not lost.
        let shown = format!("{}{}", input.typed, input.composing);
        if shown.is_empty() {
            painter.text(
                egui::pos2(x0 + 6.0, ty + 4.0),
                Align2::LEFT_TOP,
                nooksill_core::i18n::t("Type and press Enter…"),
                FontId::proportional(12.0),
                sub,
            );
        } else {
            crate::text::draw_truncated(
                painter,
                egui::pos2(x0 + 6.0, ty + 4.0),
                Align2::LEFT_TOP,
                &shown,
                w - 12.0,
                12.0,
                tc,
            );
            if !input.composing.is_empty() {
                let w_all = ui.ctx().fonts_mut(|f| {
                    f.layout_no_wrap(shown.clone(), FontId::proportional(12.0), Color32::WHITE)
                        .size()
                        .x
                });
                let w_done = ui.ctx().fonts_mut(|f| {
                    f.layout_no_wrap(
                        input.typed.to_owned(),
                        FontId::proportional(12.0),
                        Color32::WHITE,
                    )
                    .size()
                    .x
                });
                painter.line_segment(
                    [
                        egui::pos2(x0 + 6.0 + w_done, ty + 18.0),
                        egui::pos2(x0 + 6.0 + w_all, ty + 18.0),
                    ],
                    egui::Stroke::new(1.0, tc),
                );
            }
        }
    } else {
        if hover.is_some_and(|p| add.contains(p)) {
            style.paint_glass(painter, add, add.height() * 0.5, backdrop, true);
        }
        painter.text(
            egui::pos2(x0 + 2.0, ty + 4.0),
            Align2::LEFT_TOP,
            if state.todos.len() >= MAX_TODOS {
                nooksill_core::i18n::t("Limit reached (16 items)")
            } else {
                nooksill_core::i18n::t("＋ Add to-do…")
            },
            FontId::proportional(12.0),
            sub,
        );
    }

    // Bottom hint: number of pending items; the alarm badge takes this corner.
    let pending = state.pending_count();
    if pending > 0 && !input.alarm {
        painter.text(
            egui::pos2(rect.right() - pad, rect.top() + pad),
            Align2::RIGHT_TOP,
            nooksill_core::i18n::fmt("{0} to-dos", &[pending.to_string().as_str()]),
            FontId::proportional(11.0),
            sub,
        );
    }

    hits
}

/// Paints a check mark: two segments, a short left stroke and a long right
/// stroke.
///
/// Not the check character: the bundled font has no glyph for it and would
/// render a tofu box.
pub(super) fn check_mark(painter: &egui::Painter, center: egui::Pos2, r: f32, color: Color32) {
    let stroke = egui::Stroke::new(1.6, color);
    let p0 = egui::pos2(center.x - r * 0.7, center.y);
    let p1 = egui::pos2(center.x - r * 0.15, center.y + r * 0.6);
    let p2 = egui::pos2(center.x + r * 0.75, center.y - r * 0.6);
    painter.line_segment([p0, p1], stroke);
    painter.line_segment([p1, p2], stroke);
}

/// Paints a cross: two diagonals, also without the cross character.
pub(super) fn cross_mark(painter: &egui::Painter, center: egui::Pos2, r: f32, color: Color32) {
    let stroke = egui::Stroke::new(1.4, color);
    painter.line_segment(
        [
            egui::pos2(center.x - r, center.y - r),
            egui::pos2(center.x + r, center.y + r),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(center.x + r, center.y - r),
            egui::pos2(center.x - r, center.y + r),
        ],
        stroke,
    );
}
