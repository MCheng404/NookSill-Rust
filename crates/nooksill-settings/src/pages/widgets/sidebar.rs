//! Left navigation: primary entries, or one group's content tabs with a back
//! row pinned to the bottom.

use std::time::{Duration, Instant};

use egui::{Color32, CornerRadius, FontId, Rect, Sense, Stroke, Ui, Vec2, WidgetInfo};

use crate::pages::nav::{NavGroup, NavItem};
use crate::pages::{NavWipe, Page};

use super::motion::magnet_offset;
use super::*;

/// Longer than the pill so the level change reads as a drawn column.
const WIPE_S: f32 = 0.22;

/// Dispatch on whether a group is open. The filter applies to the labels
/// currently on screen, so a buried page is reachable by first selecting its
/// group (primary rows match on their tab labels too).
pub(crate) fn sidebar(ui: &mut Ui, state: &mut SettingsState) {
    let now = Instant::now();
    let wipe = state.nav_wipe.and_then(|w| {
        let t = now.saturating_duration_since(w.at).as_secs_f32() / WIPE_S;
        (t < 1.0).then_some((t.min(1.0), w.down))
    });
    if wipe.is_none() {
        state.nav_wipe = None;
    } else {
        // A deadline, not an immediate repaint: an immediate one would stop
        // the headless harness from ever settling.
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    }
    match state.sub {
        Some(group) => tabs(ui, state, group, wipe),
        None => primary(ui, state, wipe),
    }
}

/// Clip covering the revealed part of a column; widget hit rects stay put.
fn reveal_clip(rows: &[Rect], wipe: Option<(f32, bool)>, col: Rect) -> Rect {
    let Some((t, down)) = wipe else {
        return col;
    };
    if rows.is_empty() {
        return col;
    }
    let n = rows.len() as f32;
    let frontier = (t * n).min(n);
    if frontier >= n {
        return col;
    }
    let idx = frontier.floor() as usize;
    let frac = frontier - frontier.floor();
    if down {
        let r = rows[idx.min(rows.len() - 1)];
        Rect::from_min_max(
            col.min,
            egui::pos2(col.right(), r.top() + r.height() * frac),
        )
    } else {
        let r = rows[rows.len() - 1 - idx.min(rows.len() - 1)];
        Rect::from_min_max(
            egui::pos2(col.left(), r.bottom() - r.height() * frac),
            col.max,
        )
    }
}

fn primary(ui: &mut Ui, state: &mut SettingsState, wipe: Option<(f32, bool)>) {
    let filter = state.nav_filter.trim().to_lowercase();
    // (item, label, rect, response, is a content-search result)
    let mut rows: Vec<(NavItem, String, Rect, egui::Response, bool)> = Vec::new();
    for item in NavItem::PRIMARY {
        if !item.matches(&filter) {
            continue;
        }
        let id = egui::Id::unique(("nav_item", format!("{item:?}")));
        let (rect, resp) = nav_row(ui, item.label(), item.owns(state.page), id);
        rows.push((item, item.label().to_owned(), rect, resp, false));
    }

    // A search that matches a control rather than a nav label gets its own
    // result rows: tapping one lands on the page that owns the control.
    if !filter.is_empty() {
        let shown: Vec<Page> = rows
            .iter()
            .filter_map(|(item, _, _, _, result)| match item {
                NavItem::Page(p) if !result => Some(*p),
                _ => None,
            })
            .collect();
        let found: Vec<_> = crate::pages::search::hits(&filter)
            .into_iter()
            .filter(|(page, _)| !shown.contains(page))
            .collect();
        if !found.is_empty() {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(nooksill_core::i18n::t("Search results"))
                    .size(12.0)
                    .weak(),
            );
            for (page, label) in found {
                let id = egui::Id::unique(("nav_result", format!("{page:?}"), label));
                let (rect, resp) = nav_row(ui, label, false, id);
                let resp = resp.on_hover_text(page.title());
                rows.push((NavItem::Page(page), label.to_owned(), rect, resp, true));
            }
        }
    }

    // The cursor is our own state, not egui focus: a self-drawn row can be
    // reached by Tab, but ArrowUp/Down and Enter must work without it.
    // It starts at the selected row and stays hidden until an arrow is used.
    let selected = rows
        .iter()
        .position(|(item, _, _, _, result)| !result && item.owns(state.page));
    if consume_key(ui, egui::Key::ArrowDown) {
        let from = state.nav_cursor.unwrap_or(selected.unwrap_or(0));
        state.nav_cursor = Some(step_cursor(from, rows.len(), 1));
    }
    if consume_key(ui, egui::Key::ArrowUp) {
        let from = state.nav_cursor.unwrap_or(selected.unwrap_or(0));
        state.nav_cursor = Some(step_cursor(from, rows.len(), -1));
    }
    state.nav_cursor = state
        .nav_cursor
        .map(|c| c.min(rows.len().saturating_sub(1)));

    let enter = consume_key(ui, egui::Key::Enter) || consume_key(ui, egui::Key::Space);
    let right = consume_key(ui, egui::Key::ArrowRight);
    // egui reports Enter on a focused row as a click; when our cursor drove
    // the key, the click must not move the cursor back to the focused row.
    let activate = if enter || right {
        Some(state.nav_cursor.unwrap_or(selected.unwrap_or(0)))
    } else {
        let i = rows.iter().position(|(_, _, _, r, _)| r.clicked());
        if i.is_some() {
            state.nav_cursor = None;
        }
        i
    };
    let clicked = activate;
    if let Some(i) = clicked {
        state.tip = None;
        state.tip_hover = None;
        state.nav_cursor = None;
        if rows[i].4 {
            if let NavItem::Page(page) = rows[i].0 {
                open_page(state, page);
            }
        } else {
            apply(rows[i].0, state, &filter);
        }
    }

    let col = ui.max_rect();
    let rects: Vec<Rect> = rows.iter().map(|(_, _, rect, _, _)| *rect).collect();
    let clip = reveal_clip(&rects, wipe, col);
    let selected = rows
        .iter()
        .find(|(item, _, _, _, result)| !result && item.owns(state.page))
        .map(|(_, _, rect, _, _)| *rect);
    match selected {
        Some(to) => draw_pill(ui, clip, state, to),
        None => state.nav_pill = None,
    }
    for (i, (item, label, rect, resp, result)) in rows.iter().enumerate() {
        paint_nav_row(
            ui,
            clip,
            *rect,
            label,
            !result && item.owns(state.page),
            resp.hovered(),
            Some(i) == state.nav_cursor,
        );
    }

    // Only a plain page can be auto-selected: jumping into a group on a search
    // keystroke would replace the whole column unexpectedly.
    if clicked.is_none() && selected.is_none() {
        if let Some(p) = rows.iter().find_map(|(item, _, _, _, result)| match item {
            NavItem::Page(p) if !result => Some(*p),
            _ => None,
        }) {
            state.primary = NavItem::Page(p);
            state.page = p;
            state.sub = None;
        }
    }
}

/// Opens a page from a content-result row, restoring its group and tab strip.
fn open_page(state: &mut SettingsState, page: Page) {
    state.tip = None;
    state.tip_hover = None;
    if let Some(group) = NavGroup::containing(page) {
        state.primary = NavItem::Group(group);
        state.sub = Some(group);
        state.nav_wipe = Some(NavWipe {
            down: true,
            at: Instant::now(),
        });
    } else {
        state.primary = NavItem::Page(page);
        state.sub = None;
    }
    state.page = page;
}

fn apply(item: NavItem, state: &mut SettingsState, filter: &str) {
    state.primary = item;
    match item {
        NavItem::Page(p) => {
            state.page = p;
            state.sub = None;
        }
        NavItem::Group(g) => {
            state.sub = Some(g);
            state.nav_wipe = Some(NavWipe {
                down: true,
                at: Instant::now(),
            });
            // A search that matched a tab of this group lands on that tab.
            state.page = g
                .tabs()
                .iter()
                .find(|p| !filter.is_empty() && p.title().to_lowercase().contains(filter))
                .or_else(|| {
                    g.tabs().iter().find(|p| {
                        !filter.is_empty() && super::super::search::page_matches(**p, filter)
                    })
                })
                .copied()
                .unwrap_or(g.tabs()[0]);
        }
    }
}

fn tabs(ui: &mut Ui, state: &mut SettingsState, group: NavGroup, wipe: Option<(f32, bool)>) {
    let filter = state.nav_filter.trim().to_lowercase();
    // The group name is the window title in this mode; a second, smaller copy
    // at the top of the column was redundant and hard to read.
    ui.add_space(8.0);

    let mut rows: Vec<(Page, Rect, egui::Response)> = Vec::new();
    for p in group.tabs() {
        if !filter.is_empty() && !super::super::search::page_matches(*p, &filter) {
            continue;
        }
        let id = egui::Id::unique(("nav_tab", format!("{p:?}")));
        let (rect, resp) = nav_row(ui, p.title(), state.page == *p, id);
        rows.push((*p, rect, resp));
    }

    let col = ui.max_rect();
    let rects: Vec<Rect> = rows.iter().map(|(_, r, _)| *r).collect();
    let clip = reveal_clip(&rects, wipe, col);
    let back = back_row(ui, clip);

    let selected = rows.iter().position(|(p, _, _)| *p == state.page);
    if consume_key(ui, egui::Key::ArrowDown) {
        let from = state.nav_cursor.unwrap_or(selected.unwrap_or(0));
        state.nav_cursor = Some(step_cursor(from, rows.len(), 1));
    }
    if consume_key(ui, egui::Key::ArrowUp) {
        let from = state.nav_cursor.unwrap_or(selected.unwrap_or(0));
        state.nav_cursor = Some(step_cursor(from, rows.len(), -1));
    }
    state.nav_cursor = state
        .nav_cursor
        .map(|c| c.min(rows.len().saturating_sub(1)));

    let enter = consume_key(ui, egui::Key::Enter) || consume_key(ui, egui::Key::Space);
    let right = consume_key(ui, egui::Key::ArrowRight);
    let activate = if enter || right {
        Some(state.nav_cursor.unwrap_or(selected.unwrap_or(0)))
    } else {
        let i = rows.iter().position(|(_, _, r)| r.clicked());
        if i.is_some() {
            state.nav_cursor = None;
        }
        i
    };
    let clicked = activate;
    if let Some(i) = clicked {
        state.tip = None;
        state.tip_hover = None;
        state.nav_cursor = None;
        state.page = rows[i].0;
    }
    let left = consume_key(ui, egui::Key::ArrowLeft);
    if back.clicked() || (left && state.modal.is_none() && state.tip.is_none()) {
        go_back(state);
    }

    let selected = rows
        .iter()
        .find(|(p, _, _)| *p == state.page)
        .map(|(_, rect, _)| *rect);
    match selected {
        Some(to) => draw_pill(ui, clip, state, to),
        None => state.nav_pill = None,
    }
    for (i, (p, rect, resp)) in rows.iter().enumerate() {
        paint_nav_row(
            ui,
            clip,
            *rect,
            p.title(),
            *p == state.page,
            resp.hovered(),
            Some(i) == state.nav_cursor,
        );
    }
    if clicked.is_none() && selected.is_none() {
        if let Some((p, _, _)) = rows.first() {
            state.page = *p;
        }
    }

    // Escape steps out of the group. A text field, combo or editor owns Escape
    // when it has focus; a navigation row does not.
    let typing = ui
        .memory(|m| m.focused())
        .is_some_and(|id| !rows.iter().any(|(_, _, r)| r.id == id));
    if !typing
        && state.modal.is_none()
        && state.tip.is_none()
        && ui.input(|i| i.key_pressed(egui::Key::Escape))
    {
        go_back(state);
    }
}

/// Returns to the primary column, keeping the group highlighted.
fn go_back(state: &mut SettingsState) {
    if let Some(group) = state.sub {
        state.primary = NavItem::Group(group);
    }
    state.sub = None;
    state.nav_wipe = Some(NavWipe {
        down: false,
        at: Instant::now(),
    });
    state.tip = None;
    state.tip_hover = None;
}

/// Bottom-pinned return row; it stays visible while the tab strip scrolls.
fn back_row(ui: &mut Ui, clip: Rect) -> egui::Response {
    let area = ui.max_rect();
    let h = NAV_ITEM_H.min(area.height());
    let rect = Rect::from_min_size(
        egui::pos2(area.left(), area.bottom() - h),
        Vec2::new(area.width().max(1.0), h.max(1.0)),
    );
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    let label = nooksill_core::i18n::t("< Back");
    let (r, resp) = row.allocate_exact_size(Vec2::new(rect.width(), h), Sense::click());
    let draw = r.translate(magnet_offset(&row, r, 2.0, 40.0));
    let vis = row.visuals();
    let accent = vis.selection.bg_fill;
    let p = row.painter().with_clip_rect(clip);
    // Always-on accent fill plus a left bar: a hover-only row at the bottom of
    // a long tab list was too easy to miss, and this is the only way out.
    let alpha = if resp.hovered() { 46 } else { 26 };
    p.rect_filled(
        draw,
        CornerRadius::same(13),
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), alpha),
    );
    p.rect_filled(
        Rect::from_min_size(
            egui::pos2(draw.left() + 5.0, draw.top() + 7.0),
            Vec2::new(3.0, (draw.height() - 14.0).max(1.0)),
        ),
        CornerRadius::same(2),
        accent,
    );
    p.text(
        egui::pos2(draw.left() + 16.0, draw.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        vis.strong_text_color(),
    );
    // The shortcut is part of the affordance: without it nobody guesses that
    // Escape also goes back.
    p.text(
        egui::pos2(draw.right() - 10.0, draw.center().y),
        egui::Align2::RIGHT_CENTER,
        "Esc",
        FontId::monospace(10.5),
        vis.weak_text_color(),
    );
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, label));
    resp
}

/// Allocates one full-width navigation row; painting happens in a second pass
/// so the sliding pill can sit below every label.
fn nav_row(ui: &mut Ui, text: &str, selected: bool, id: egui::Id) -> (Rect, egui::Response) {
    let width = ui.available_width();
    // Stable ids: focus survives to the next frame only when the widget is
    // allocated under the same id, not an `Id::unique()` per frame.
    let (rect, resp) = ui
        .push_id(id, |ui| {
            ui.allocate_exact_size(
                Vec2::new(width, NAV_ITEM_H),
                Sense::CLICK | Sense::focusable_noninteractive(),
            )
        })
        .inner;
    // Self-drawn widgets must report themselves, or screen readers and
    // kittest cannot find the node.
    resp.widget_info(|| WidgetInfo::selected(egui::Role::Tab, true, selected, text));
    if resp.clicked() {
        resp.request_focus();
    }
    (rect, resp)
}

/// Consumes one key-press event so a multi-step harness frame moves once.
fn consume_key(ui: &Ui, key: egui::Key) -> bool {
    let mut pressed = false;
    ui.input_mut(|i| {
        if let Some(pos) = i.events.iter().position(|e| {
            matches!(
                e,
                egui::Event::Key {
                    key: k,
                    pressed: true,
                    repeat: false,
                    ..
                } if *k == key
            )
        }) {
            i.events.remove(pos);
            pressed = true;
        }
    });
    pressed
}

/// Advances an index over `len` rows, wrapping at both ends.
fn step_cursor(cursor: usize, len: usize, delta: i32) -> usize {
    if len == 0 {
        return 0;
    }
    (cursor as i32 + delta).rem_euclid(len as i32) as usize
}

/// Label and hover fill of one row; the selection background is the pill.
fn paint_nav_row(
    ui: &Ui,
    clip: Rect,
    rect: Rect,
    text: &str,
    selected: bool,
    hovered: bool,
    focused: bool,
) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter().with_clip_rect(clip);
    // The magnet moves the drawing; the hit rect stays put.
    let draw = rect.translate(magnet_offset(ui, rect, 2.5, 56.0));
    let vis = ui.visuals();
    if hovered && !selected {
        p.rect_filled(draw, CornerRadius::same(13), hover(ui));
    }
    if focused {
        // Keyboard users need to see where Tab / the arrow keys landed.
        p.rect_stroke(
            draw.shrink(0.5),
            CornerRadius::same(13),
            Stroke::new(1.0, vis.selection.stroke.color),
            egui::StrokeKind::Inside,
        );
    }
    let fg = if selected {
        // The accent paints the pill; accent text on an accent-tinted pill
        // loses contrast in light themes with a pale system colour.
        vis.strong_text_color()
    } else if hovered {
        vis.strong_text_color()
    } else {
        vis.text_color()
    };
    p.text(
        egui::pos2(draw.left() + 14.0, draw.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.0),
        fg,
    );
}

/// Slides the accent-filled selection block to `to`.
///
/// 160 ms ease-out cubic: WinUI's navigation pill uses 150 ms, and anything
/// past ~250 ms reads as lag rather than motion.
fn draw_pill(ui: &Ui, clip: Rect, state: &mut SettingsState, to: Rect) {
    let now = Instant::now();
    let pill = match state.nav_pill {
        // Target unchanged: keep the running slide.
        Some(p) if p.to == to => p,
        // Target moved: start again from wherever the pill is right now.
        Some(p) => crate::pages::NavPill {
            from: p.cur(now),
            to,
            at: now,
        },
        None => crate::pages::NavPill {
            from: to,
            to,
            at: now,
        },
    };
    let running = pill.running(now);
    ui.painter().with_clip_rect(clip).rect_filled(
        pill.cur(now),
        CornerRadius::same(13),
        ui.visuals().selection.bg_fill.linear_multiply(0.70),
    );
    state.nav_pill = Some(pill);
    if running {
        // A deadline, not an immediate repaint: the next frame is only needed
        // after a display interval, and an immediate request would keep the
        // headless harness from ever settling.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(16));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(rows: usize) -> Vec<Rect> {
        (0..rows)
            .map(|i| Rect::from_min_size(egui::pos2(0.0, i as f32 * 40.0), egui::vec2(100.0, 40.0)))
            .collect()
    }

    #[test]
    fn down_reveal_grows_from_the_top() {
        let col = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 160.0));
        let rows = column(4);
        let early = reveal_clip(&rows, Some((0.125, true)), col);
        assert_eq!(early.max.y, 20.0, "first row half revealed");
        let mid = reveal_clip(&rows, Some((0.5, true)), col);
        assert_eq!(mid.max.y, 80.0, "two rows fully revealed");
        assert_eq!(reveal_clip(&rows, Some((1.0, true)), col), col);
    }

    #[test]
    fn up_reveal_grows_from_the_bottom() {
        let col = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 160.0));
        let rows = column(4);
        let early = reveal_clip(&rows, Some((0.125, false)), col);
        assert_eq!(early.min.y, 140.0, "last row half revealed");
        let mid = reveal_clip(&rows, Some((0.5, false)), col);
        assert_eq!(mid.min.y, 80.0, "two rows fully revealed");
        assert_eq!(reveal_clip(&rows, Some((1.0, false)), col), col);
    }

    #[test]
    fn no_wipe_leaves_the_column_visible() {
        let col = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 160.0));
        assert_eq!(reveal_clip(&column(4), None, col), col);
        assert_eq!(reveal_clip(&[], Some((0.5, true)), col), col);
    }

    #[test]
    fn opening_a_group_starts_a_downward_reveal() {
        let mut state = SettingsState::default();
        apply(NavItem::Group(NavGroup::Look), &mut state, "");
        assert_eq!(state.sub, Some(NavGroup::Look));
        assert!(state.nav_wipe.is_some_and(|w| w.down));
    }

    #[test]
    fn returning_starts_an_upward_reveal() {
        let mut state = SettingsState {
            sub: Some(NavGroup::Look),
            ..SettingsState::default()
        };
        go_back(&mut state);
        assert!(state.sub.is_none());
        assert!(state.nav_wipe.is_some_and(|w| !w.down));
    }
}
