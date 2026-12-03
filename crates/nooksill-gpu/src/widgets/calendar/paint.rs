//! The calendar panel painter.

use super::*;

/// English weekday names; the Chinese names come from core::calendar.
const WEEKDAY_EN: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// One source for both painting and the fit test below.
const SIDE_PAD: f32 = 18.0;
const TOP_PAD: f32 = 16.0;
const NAV_H: f32 = 34.0;
const HEAD_GAP: f32 = 10.0;
/// Inner padding of the glass frame that wraps the whole date block.
const GRID_PAD: f32 = 8.0;
const HEAD_H: f32 = 24.0;
const CELL_H: f32 = 46.0;
const INFO_GAP: f32 = 12.0;
const INFO_TOP: f32 = 10.0;
const LINE_H: f32 = 22.0;

const FONT_NAV: f32 = 15.0;
const FONT_TODAY: f32 = 13.0;
const FONT_WEEKDAY: f32 = 11.5;
const FONT_DAY: f32 = 15.5;
const FONT_SUB: f32 = 10.0;
const FONT_INFO: f32 = 12.5;

const BW: f32 = 26.0;
const TODAY_W: f32 = 52.0;
const FRAME_R: f32 = 14.0;
/// Half-width reserved for the year/month title, so the arrows flanking it
/// never touch the glyphs in either language.
const TITLE_HALF: f32 = 48.0;

/// A day already gone by.
///
/// Scoped to the month on screen and only when that is the current month:
/// paging back must not grey out a whole month, and the neighbouring-month
/// cells that pad the grid keep their own faint tone instead.
fn is_past(c: &calendar::DayCell, state: &CalendarState, today: (i32, u32, u32)) -> bool {
    c.in_month
        && (state.year, state.month) == (today.0, today.1)
        && (c.year, c.month, c.day) < today
}

/// Neutral grey for those days: desaturated rather than merely dimmed, so it
/// reads as "spent" next to the weekend red and the accent disc.
fn past_ink(style: &PanelStyle) -> Color32 {
    grey(style, 170)
}

/// The padding cells that belong to the neighbouring months.
///
/// Dimmer than a spent day: `style.faint()` is lighter than `ink_sub()` in dark
/// mode, which made last month's trailing days shout louder than this month's
/// past ones. The order is today, then upcoming, then spent, then padding.
fn pad_ink(style: &PanelStyle) -> Color32 {
    grey(style, 96)
}

fn grey(style: &PanelStyle, alpha: u8) -> Color32 {
    let c = style.ink_sub();
    let g = ((u16::from(c.r()) + u16::from(c.g()) + u16::from(c.b())) / 3) as u8;
    Color32::from_rgba_unmultiplied(g, g, g, alpha)
}

/// The year and month as one title. Chinese uses the two existing catalogue
/// keys; English uses ISO year-month, which needs no new key and is short
/// enough to sit between the arrows.
fn title(state: &CalendarState) -> String {
    let y = state.year.to_string();
    let m = state.month.to_string();
    if nooksill_core::i18n::language() == nooksill_core::i18n::Language::En {
        format!("{:04}-{:02}", state.year, state.month)
    } else {
        format!(
            "{}{}",
            nooksill_core::i18n::fmt("Year {0}", &[y.as_str()]),
            nooksill_core::i18n::fmt("Month {0}", &[m.as_str()]),
        )
    }
}

/// Paints one compact navigation row, the framed date block and three detail
/// lines. Everything is positioned explicitly. Returns the frame's hit rects.
pub(super) fn draw_panel(
    ui: &mut egui::Ui,
    dark: bool,
    backdrop: Option<crate::frost::Backdrop>,
    state: &CalendarState,
    today: (i32, u32, u32),
    hover: Option<Hit>,
) -> Hits {
    let rect = ui.max_rect();
    let painter = ui.painter().clone();

    let style = PanelStyle::current(dark, backdrop.is_some());
    style.paint_frame(&painter, rect);
    let (tc, sub) = (style.ink(), style.ink_sub());
    let accent = crate::widgets::style::accent().unwrap_or(ui.visuals().selection.bg_fill);
    let red = crate::widgets::style::danger();
    let line_c = style.line();
    let past = past_ink(&style);
    let faded = pad_ink(&style);

    let x0 = rect.left() + PM + SIDE_PAD;
    let y0 = rect.top() + PM + TOP_PAD;
    let cw = PANEL_W - 2.0 * PM - 2.0 * SIDE_PAD;
    let mut hits = Hits::default();

    // One centred group: year pair, month pair, title between them. Today sits
    // alone at the right edge.
    let cx = x0 + cw * 0.5;
    let nx = [
        cx - TITLE_HALF - 6.0 - 2.0 * BW - 2.0,
        cx + TITLE_HALF + 6.0 + BW + 2.0,
        cx - TITLE_HALF - 6.0 - BW,
        cx + TITLE_HALF + 6.0,
        x0 + cw - TODAY_W,
    ];
    let nw = [BW, BW, BW, BW, TODAY_W];
    for i in 0..5 {
        hits.nav[i] = EguiRect::from_min_size(egui::pos2(nx[i], y0), egui::vec2(nw[i], NAV_H));
        if i == 4 {
            if matches!(hover, Some(Hit::Nav(4))) {
                style.paint_glass_accent(&painter, hits.nav[i], NAV_H * 0.5, backdrop, accent);
            } else {
                style.paint_glass(&painter, hits.nav[i], NAV_H * 0.5, backdrop, false);
                painter.rect_filled(
                    hits.nav[i],
                    PanelStyle::pill(NAV_H),
                    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 46),
                );
            }
        } else if matches!(hover, Some(Hit::Nav(j)) if j == i) {
            style.paint_glass(&painter, hits.nav[i], NAV_H * 0.5, backdrop, true);
        }
    }

    // Chevrons as segments, not glyphs: the bundled font may lack them. A double
    // chevron steps the year, a single one the month.
    for (idx, left) in [(0_usize, nx[0]), (1, nx[1]), (2, nx[2]), (3, nx[3])] {
        let ccx = left + BW * 0.5;
        let ccy = y0 + NAV_H * 0.5;
        let dir = if idx % 2 == 0 { -1.0 } else { 1.0 };
        let stroke = Stroke::new(1.7, tc);
        let passes = if idx < 2 { 2 } else { 1 };
        for p in 0..passes {
            let off = if passes == 2 {
                (p as f32 - 0.5) * 5.0
            } else {
                0.0
            };
            painter.line_segment(
                [
                    egui::pos2(ccx - dir * 2.5 + off, ccy - 4.5),
                    egui::pos2(ccx + dir * 2.5 + off, ccy),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(ccx + dir * 2.5 + off, ccy),
                    egui::pos2(ccx - dir * 2.5 + off, ccy + 4.5),
                ],
                stroke,
            );
        }
    }

    painter.text(
        egui::pos2(cx, y0 + NAV_H * 0.5),
        Align2::CENTER_CENTER,
        title(state),
        FontId::proportional(FONT_NAV),
        tc,
    );
    painter.text(
        hits.nav[4].center(),
        Align2::CENTER_CENTER,
        nooksill_core::i18n::t("Today"),
        FontId::proportional(FONT_TODAY),
        if matches!(hover, Some(Hit::Nav(4))) {
            Color32::WHITE
        } else {
            accent
        },
    );

    // One glass sheet with a rim around the whole date block, instead of the
    // grid floating loose on the panel fill.
    let frame_top = y0 + NAV_H + HEAD_GAP;
    let frame_h = 2.0 * GRID_PAD + HEAD_H + 6.0 * CELL_H;
    let frame = EguiRect::from_min_size(egui::pos2(x0, frame_top), egui::vec2(cw, frame_h));
    style.paint_glass(&painter, frame, FRAME_R, backdrop, false);
    painter.rect_stroke(
        frame,
        FRAME_R,
        Stroke::new(1.0, line_c),
        egui::StrokeKind::Inside,
    );

    let gx = x0 + GRID_PAD;
    let gcw = cw - 2.0 * GRID_PAD;
    let cell_w = gcw / 7.0;
    let wy = frame_top + GRID_PAD;
    let gy = wy + HEAD_H;
    for i in 0..7 {
        let name = calendar::weekday_name(((i + 1) % 7) as u32);
        painter.text(
            egui::pos2(gx + (i as f32 + 0.5) * cell_w, wy + HEAD_H * 0.5),
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(FONT_WEEKDAY),
            if i >= 5 { red } else { sub },
        );
    }

    let sel = state.selected;
    for (k, c) in state.cells().iter().enumerate() {
        let col = k % 7;
        let row = k / 7;
        let x = gx + col as f32 * cell_w;
        let y = gy + row as f32 * CELL_H;
        hits.cell[k] = EguiRect::from_min_size(egui::pos2(x, y), egui::vec2(cell_w, CELL_H));

        let is_today = (c.year, c.month, c.day) == today;
        let is_sel = (c.year, c.month, c.day) == sel;
        let spent = is_past(c, state, today);
        let r = (cell_w.min(CELL_H)) * 0.5 - 2.0;
        let ccx = x + cell_w * 0.5;
        let ccy = y + CELL_H * 0.5 - 2.0;

        let hovered = matches!(hover, Some(Hit::Cell(j)) if j == k);
        let disc = EguiRect::from_center_size(egui::pos2(ccx, ccy), egui::vec2(2.0 * r, 2.0 * r));
        if is_today {
            style.paint_glass_accent(&painter, disc, r, backdrop, accent);
        } else if hovered || is_sel {
            // Only these get a surface; a disc under all 42 cells would bury the
            // grid and cost 42 meshes a frame.
            style.paint_glass(&painter, disc, r, backdrop, hovered);
        }
        if is_sel && !is_today {
            painter.circle_stroke(egui::pos2(ccx, ccy), r, Stroke::new(1.8, accent));
        } else if is_sel {
            painter.circle_stroke(
                egui::pos2(ccx, ccy),
                r - 2.0,
                Stroke::new(1.6, Color32::WHITE),
            );
        }

        let num_color = if is_today {
            Color32::WHITE
        } else if spent {
            past
        } else if !c.in_month {
            faded
        } else if col >= 5 {
            red
        } else {
            tc
        };
        painter.text(
            egui::pos2(ccx, ccy - 1.0),
            Align2::CENTER_BOTTOM,
            c.day.to_string(),
            FontId::proportional(FONT_DAY),
            num_color,
        );

        let sub_color = if is_today {
            Color32::from_rgba_unmultiplied(255, 255, 255, 230)
        } else if spent {
            past
        } else if !c.in_month {
            faded
        } else if c.highlight {
            red
        } else {
            sub
        };
        painter.text(
            egui::pos2(ccx, ccy + 1.0),
            Align2::CENTER_TOP,
            &c.sub,
            FontId::proportional(FONT_SUB),
            sub_color,
        );
    }

    // Selected day: date, lunar, next term. The standalone ganzhi line is gone;
    // its year and month pillars already appear in `lunar_text`.
    let info_y = frame.bottom() + INFO_GAP;
    painter.line_segment(
        [egui::pos2(x0, info_y), egui::pos2(x0 + cw, info_y)],
        Stroke::new(1.0, line_c),
    );

    let (sy, sm, sd) = sel;
    let weekday = calendar::weekday_of(sy, sm, sd);
    let weekday_text = if nooksill_core::i18n::language() == nooksill_core::i18n::Language::En {
        WEEKDAY_EN
            .get(weekday as usize)
            .copied()
            .unwrap_or("Sun")
            .to_owned()
    } else {
        calendar::weekday_name(weekday).to_owned()
    };
    let line1 = nooksill_core::i18n::fmt(
        "{0}-{1}-{2}  {3}{4}",
        &[
            (sy).to_string().as_str(),
            (sm).to_string().as_str(),
            (sd).to_string().as_str(),
            weekday_text.as_str(),
            (if sel == today {
                nooksill_core::i18n::t("  · Today")
            } else {
                ""
            })
            .to_string()
            .as_str(),
        ],
    );
    let line2 = match calendar::solar_to_lunar(sy, sm, sd) {
        Some(l) => nooksill_core::i18n::fmt(
            "Lunar  {0}",
            &[(calendar::lunar_text(l)).to_string().as_str()],
        ),
        None => nooksill_core::i18n::t("Lunar  (1901-2099 only)").to_owned(),
    };
    let line3 = match calendar::next_term(sy, sm, sd) {
        Some((y, n, days)) => {
            let (tm, td) = calendar::term_date(y, n);
            nooksill_core::i18n::fmt(
                "Next solar term  {0}  {1}/{2} ({3} days left)",
                &[
                    (calendar::term_name(n)).to_string().as_str(),
                    (tm).to_string().as_str(),
                    (td).to_string().as_str(),
                    (days).to_string().as_str(),
                ],
            )
        }
        None => String::new(),
    };

    for (i, (text, color)) in [(line1, tc), (line2, tc), (line3, sub)].iter().enumerate() {
        crate::text::draw_truncated(
            &painter,
            egui::pos2(x0, info_y + INFO_TOP + i as f32 * LINE_H),
            Align2::LEFT_TOP,
            text,
            cw,
            FONT_INFO,
            *color,
        );
    }

    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The compacted layout must still fit, and the flanking arrows must clear
    /// both the title and Today.
    #[test]
    fn the_compact_layout_fits_and_the_nav_group_stays_apart() {
        let y0 = PM + TOP_PAD;
        let frame_top = y0 + NAV_H + HEAD_GAP;
        let frame_h = 2.0 * GRID_PAD + HEAD_H + 6.0 * CELL_H;
        let info_y = frame_top + frame_h + INFO_GAP;
        let last_line = info_y + INFO_TOP + 2.0 * LINE_H + FONT_INFO + 2.0;
        assert!(
            last_line < PANEL_H - PM,
            "last detail line overflows: {last_line}"
        );

        let cw = PANEL_W - 2.0 * PM - 2.0 * SIDE_PAD;
        let cell_w = (cw - 2.0 * GRID_PAD) / 7.0;
        assert!(cell_w >= CELL_H * 0.9, "cells became narrow strips");

        // Rightmost year arrow versus the left edge of Today.
        let next_year_right = cw * 0.5 + TITLE_HALF + 6.0 + 2.0 * BW + 2.0;
        assert!(
            next_year_right < cw - TODAY_W,
            "the year arrow overlaps Today: {next_year_right}"
        );
    }

    /// Greying is scoped to the current month on screen. Paging away must not
    /// dim anything, and the padding cells keep their own tone.
    #[test]
    fn only_days_gone_by_in_the_current_month_are_dimmed() {
        let today = (2026, 11, 19);
        let mut state = CalendarState::new(today);
        let (gone, ahead, pad, now) = {
            let cells = state.cells();
            let at = |day: u32| {
                cells
                    .iter()
                    .find(|c| c.in_month && c.day == day)
                    .expect("that day")
            };
            let padding = cells.iter().find(|c| !c.in_month).expect("padding");
            let current = cells
                .iter()
                .find(|c| (c.year, c.month, c.day) == today)
                .expect("today");
            (
                is_past(at(10), &state, today),
                is_past(at(25), &state, today),
                is_past(padding, &state, today),
                is_past(current, &state, today),
            )
        };
        assert!(gone, "the 10th is gone");
        assert!(!ahead, "the 25th is still ahead");
        assert!(!pad, "padding cells keep faint");
        assert!(!now, "today is never spent");

        // Same day number, a month back: the whole month must stay readable.
        state.step(-1, 0);
        let back = {
            let cells = state.cells();
            let c = cells
                .iter()
                .find(|c| c.in_month && c.day == 10)
                .expect("the 10th of the previous month");
            is_past(c, &state, today)
        };
        assert!(!back, "paging back greys nothing");
    }
}
