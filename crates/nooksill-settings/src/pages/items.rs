//! Items page: manage what sits on the dock bar.
//!
//! Three cards: dock items, groups, and creation. The item list is a snapshot
//! synced by the host program, which owns the real state.

use std::time::Duration;

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, RichText, Sense, Stroke, Ui, Vec2,
};

use nooksill_core::item::{Item, ItemKind};

use super::items_form::{begin_edit, edit_form};
use super::items_layout::{
    drag_handle, drag_target, icon_tile, separator_gap, separator_line, GRIP_W,
};
use super::widgets::{card, card_with_header, small_button, small_toggle, Ctx};
use super::{Command, ItemDrag, ItemDragFx, ItemView, LibIcon};

/// Badge text for an item kind.
fn kind_tag(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::File => nooksill_core::i18n::t("App"),
        ItemKind::Folder => nooksill_core::i18n::t("Folder"),
        ItemKind::Url => nooksill_core::i18n::t("Web page"),
        ItemKind::Separator => nooksill_core::i18n::t("Separator"),
        ItemKind::Group => nooksill_core::i18n::t("Group"),
        ItemKind::Trash => nooksill_core::i18n::t("Recycle Bin"),
        ItemKind::Note => nooksill_core::i18n::t("Notes"),
    }
}

/// Second line of an item row: path or child count.
fn detail(item: &Item) -> String {
    match item.kind {
        ItemKind::Separator => String::new(),
        ItemKind::Group => {
            nooksill_core::i18n::fmt("{0} items", &[item.kids.len().to_string().as_str()])
        }
        ItemKind::Trash => nooksill_core::i18n::t("System Recycle Bin").to_owned(),
        _ => {
            if item.path.is_empty() {
                nooksill_core::i18n::t("(No target)").to_owned()
            } else {
                item.path.clone()
            }
        }
    }
}

pub(super) fn page(ctx: &mut Ctx<'_>, ui: &mut Ui) {
    items_card(ctx, ui);
    groups_card(ctx, ui);
    create_card(ctx, ui);
}

/// Grid cell bounds and spacing on the items card. The side is derived from
/// available width, so a higher DPI (fewer logical points) still gets a
/// readable square cell.
const CELL_MIN: f32 = 96.0;
const CELL_MAX: f32 = 132.0;
const CELL_GAP: f32 = 8.0;

/// Dock items: rename, edit path and arguments, reorder, remove.
fn items_card(ctx: &mut Ctx<'_>, ui: &mut Ui) {
    let t = nooksill_core::i18n::t;
    card_with_header(
        ctx,
        ui,
        t("Dock items"),
        t("Everything on the bar is here. Changes apply and save immediately."),
        |ctx, ui| {
            // View switch sits in the title row, not in the item list.
            if small_toggle(ui, t("Icons"), "", ctx.state.items_view == ItemView::Grid) {
                ctx.state.items_view = ItemView::Grid;
                ctx.state.item_drag = None;
            }
            if small_toggle(ui, t("List"), "", ctx.state.items_view == ItemView::List) {
                ctx.state.items_view = ItemView::List;
                ctx.state.item_drag = None;
            }
        },
        |ctx, ui| {
            if ctx.state.items.is_empty() {
                ui.label(
                    RichText::new(t(
                        "No items yet. Add some on the Add page or drop files onto the Dock.",
                    ))
                    .small()
                    .weak(),
                );
                return;
            }

            let items = ctx.state.items.clone();
            let icons = ctx.state.item_icons.clone();
            let mut rects: Vec<Rect> = Vec::with_capacity(items.len());
            let mut grips: Vec<egui::Response> = Vec::with_capacity(items.len());
            match ctx.state.items_view {
                ItemView::List => {
                    for (i, item) in items.iter().enumerate() {
                        let (rect, grip) = list_row(ctx, ui, i, item, icons.get(i));
                        rects.push(rect);
                        grips.push(grip);
                    }
                }
                ItemView::Grid => {
                    let avail = ui.available_width();
                    let cols = ((avail + CELL_GAP) / (CELL_MIN + CELL_GAP))
                        .floor()
                        .max(1.0) as usize;
                    let cell = ((avail - CELL_GAP * (cols - 1) as f32) / cols as f32)
                        .clamp(64.0, CELL_MAX);
                    let mut cells = Vec::new();
                    egui::Grid::new("dock-items-grid")
                        .num_columns(cols)
                        .spacing([CELL_GAP, CELL_GAP])
                        .show(ui, |ui| {
                            for i in 0..items.len() {
                                cells.push(grid_cell(ctx, ui, i, &items, &icons, cell));
                                if (i + 1) % cols == 0 {
                                    ui.end_row();
                                }
                            }
                        });
                    for (rect, grip) in cells {
                        rects.push(rect);
                        grips.push(grip);
                    }
                }
            }

            let now = ui.input(|input| input.time) as f32;
            for (i, grip) in grips.iter().enumerate() {
                if grip.drag_started() {
                    ctx.state.item_drag = Some(ItemDrag { from: i, to: i });
                }
                if grip.dragged() {
                    if let Some(pos) = ui.input(|input| input.pointer.hover_pos()) {
                        let to = drag_target(&rects, pos);
                        if let Some(drag) = ctx.state.item_drag.as_mut() {
                            drag.to = to;
                        }
                    }
                }
                if grip.drag_stopped() {
                    if let Some(drag) = ctx.state.item_drag.take() {
                        if drag.from != drag.to {
                            ctx.out.command = Some(Command::MoveItem(
                                drag.from,
                                drag.to as i32 - drag.from as i32,
                            ));
                            ctx.state.item_drag_fx = Some(ItemDragFx {
                                to: drag.to,
                                started: now,
                            });
                        }
                    }
                }
            }

            let accent = ui.visuals().selection.stroke.color;
            if let Some(drag) = ctx.state.item_drag {
                // Source recedes, target breathes, and a compact ghost follows
                // the pointer. Painter-only: layout stays fixed while dragging.
                if let Some(rect) = rects.get(drag.from) {
                    ui.painter().rect_filled(
                        *rect,
                        CornerRadius::same(11),
                        Color32::from_black_alpha(42),
                    );
                }
                if let Some(rect) = rects.get(drag.to) {
                    let pulse = 0.5 + 0.5 * (now * 12.0).sin();
                    ui.painter().rect_stroke(
                        rect.expand(1.0),
                        CornerRadius::same(11),
                        Stroke::new(1.5 + pulse, accent),
                        egui::StrokeKind::Inside,
                    );
                }
                if let Some(pos) = ui.input(|input| input.pointer.hover_pos()) {
                    let ghost = Rect::from_center_size(pos, Vec2::new(112.0, 30.0));
                    ui.painter().rect_filled(
                        ghost,
                        CornerRadius::same(10),
                        ui.visuals().faint_bg_color,
                    );
                    ui.painter().rect_stroke(
                        ghost,
                        CornerRadius::same(10),
                        Stroke::new(1.5, accent),
                        egui::StrokeKind::Inside,
                    );
                    let label = items.get(drag.from).map_or("", |item| item.name.as_str());
                    ui.painter().text(
                        ghost.center(),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(12.0),
                        ui.visuals().text_color(),
                    );
                }
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            }
            if let Some(fx) = ctx.state.item_drag_fx {
                let age = now - fx.started;
                if age >= 0.24 {
                    ctx.state.item_drag_fx = None;
                } else if let Some(rect) = rects.get(fx.to) {
                    let a = ((1.0 - age / 0.24) * 190.0).round() as u8;
                    ui.painter().rect_stroke(
                        rect.expand(1.0),
                        CornerRadius::same(11),
                        Stroke::new(
                            2.0,
                            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), a),
                        ),
                        egui::StrokeKind::Inside,
                    );
                    ui.ctx().request_repaint_after(Duration::from_millis(16));
                }
            }
        },
    );
}

/// One list row: grip, icon, name/detail and the command buttons.
fn list_row(
    ctx: &mut Ctx<'_>,
    ui: &mut Ui,
    index: usize,
    item: &Item,
    icon: Option<&LibIcon>,
) -> (Rect, egui::Response) {
    let t = nooksill_core::i18n::t;
    let editing = ctx.state.editing == Some(index);
    let can_up = index > 0;
    let can_down = index + 1 < ctx.state.items.len();
    let separator = item.kind == ItemKind::Separator;
    let name = if separator {
        kind_tag(item.kind)
    } else if item.name.is_empty() {
        t("(Untitled)")
    } else {
        item.name.as_str()
    };
    let row = ui.horizontal(|ui| {
        let grip = drag_handle(ui, t("Drag to reorder"));
        if separator {
            let (line_rect, _) = ui.allocate_exact_size(
                Vec2::new((ui.available_width() - 206.0).max(120.0), 24.0),
                Sense::hover(),
            );
            separator_line(ui, line_rect, name);
        } else {
            let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
            icon_tile(ui, icon_rect, name, icon);
            ui.add_space(4.0);
        }
        if !separator {
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - GRIP_W - 200.0).max(110.0));
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("[{}]", kind_tag(item.kind)))
                            .small()
                            .weak(),
                    );
                    let hit = ui
                        .add(egui::Label::new(RichText::new(name).strong()).sense(Sense::click()));
                    if hit.clicked() {
                        begin_edit(ctx, index, item);
                    }
                    hit.on_hover_text(t("Rename, change the target and arguments"));
                });
                let note = detail(item);
                if !note.is_empty() {
                    ui.label(RichText::new(note).small().weak());
                }
            });
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if small_button(ui, t("Delete"), t("Remove this item from the Dock")) {
                ctx.out.command = Some(Command::RemoveItem(index));
            }
            if small_button(ui, t("Edit"), t("Rename, change the target and arguments")) {
                begin_edit(ctx, index, item);
            }
            // Group move actions apart from the destructive ones.
            ui.add_space(6.0);
            if can_down && small_button(ui, "↓", t("Move down")) {
                ctx.out.command = Some(Command::MoveItem(index, 1));
            }
            if can_up && small_button(ui, "↑", t("Move up")) {
                ctx.out.command = Some(Command::MoveItem(index, -1));
            }
        });
        grip
    });
    let grip = row.inner;
    let rect = row.response.rect;
    ui.add_space(6.0);

    if editing {
        edit_form(ctx, ui, index, item);
    }
    (rect, grip)
}

/// Neighbour data for a separator cell: name and optional decoded icon.
fn neighbor<'a>(
    items: &'a [Item],
    icons: &'a [LibIcon],
    index: usize,
) -> Option<(&'a str, Option<&'a LibIcon>)> {
    let item = items.get(index)?;
    let name = if item.name.is_empty() {
        "(Untitled)"
    } else {
        item.name.as_str()
    };
    Some((name, icons.get(index)))
}

/// One icon-view cell. The whole cell clicks to edit; the grip owns drags.
fn grid_cell(
    ctx: &mut Ctx<'_>,
    ui: &mut Ui,
    index: usize,
    items: &[Item],
    icons: &[LibIcon],
    cell: f32,
) -> (Rect, egui::Response) {
    let t = nooksill_core::i18n::t;
    let item = &items[index];
    let icon = icons.get(index);
    let name = if item.name.is_empty() {
        t("(Untitled)")
    } else {
        item.name.as_str()
    };
    // Whole cell is the drag source: no small grip to aim at. CLICK | DRAG
    // keeps click-to-edit without the focus latency of `click_and_drag`.
    let (rect, grip) = ui.allocate_exact_size(Vec2::splat(cell), Sense::CLICK | Sense::DRAG);
    grip.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    if grip.clicked() {
        begin_edit(ctx, index, item);
    }

    {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(12), ui.visuals().faint_bg_color);
        p.rect_stroke(
            rect,
            CornerRadius::same(12),
            Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
            egui::StrokeKind::Inside,
        );
    }

    let separator = item.kind == ItemKind::Separator;
    let icon_rect = if separator {
        Rect::from_center_size(
            rect.center() - Vec2::new(0.0, 6.0),
            Vec2::new(cell - 16.0, cell * 0.34),
        )
    } else {
        Rect::from_center_size(
            rect.center() - Vec2::new(0.0, cell * 0.11),
            Vec2::splat(cell * 0.36),
        )
    };
    if separator {
        let left = index.checked_sub(1).and_then(|i| neighbor(items, icons, i));
        let right = neighbor(items, icons, index + 1);
        separator_gap(ui, icon_rect, left, right);
    } else {
        icon_tile(ui, icon_rect, name, icon);
    }
    let caption = if separator { kind_tag(item.kind) } else { name };
    let shown: String = caption.chars().take(9).collect();
    ui.painter().text(
        rect.center() + Vec2::new(0.0, cell * 0.30),
        Align2::CENTER_CENTER,
        shown,
        FontId::proportional(11.0),
        ui.visuals().text_color(),
    );

    (rect, grip)
}

/// Groups: move items in and out, dissolve.
fn groups_card(ctx: &mut Ctx<'_>, ui: &mut Ui) {
    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Group"),
        nooksill_core::i18n::t(
            "Collect scattered items into a group; a group occupies one icon on the bar.",
        ),
        |ctx, ui| {
            let groups: Vec<(usize, Item)> = ctx
                .state
                .items
                .iter()
                .enumerate()
                .filter(|(_, it)| it.kind == ItemKind::Group)
                .map(|(i, it)| (i, it.clone()))
                .collect();
            if groups.is_empty() {
                ui.label(
                    RichText::new(nooksill_core::i18n::t(
                        "No groups yet. Create one in New below.",
                    ))
                    .small()
                    .weak(),
                );
                return;
            }
            for (gi, group) in groups {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&group.name).strong());
                    ui.label(
                        RichText::new(nooksill_core::i18n::fmt(
                            "{0} items",
                            &[group.kids.len().to_string().as_str()],
                        ))
                        .small()
                        .weak(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if small_button(
                            ui,
                            nooksill_core::i18n::t("Dissolve"),
                            nooksill_core::i18n::t(
                                "Put all children back on the bar and remove the group",
                            ),
                        ) {
                            ctx.out.command = Some(Command::DissolveGroup(gi));
                        }
                    });
                });
                if group.kids.is_empty() {
                    ui.label(
                        RichText::new(nooksill_core::i18n::t("Empty group. Select an item above and set its Group field to this one."))
                            .small()
                            .weak(),
                    );
                } else {
                    for (ki, kid) in group.kids.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("· {}", display_name(kid))).small());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if small_button(
                                    ui,
                                    nooksill_core::i18n::t("Move out"),
                                    nooksill_core::i18n::t("Put this child back on the bar"),
                                ) {
                                    ctx.out.command = Some(Command::ExtractKid(gi, ki));
                                }
                                // Words instead of arrows: the item rows above
                                // already use arrows, and both lists share the
                                // page.
                                if ki + 1 < group.kids.len()
                                    && small_button(
                                        ui,
                                        nooksill_core::i18n::t("Move later"),
                                        nooksill_core::i18n::t("Move one slot later in the group"),
                                    )
                                {
                                    ctx.out.command = Some(Command::MoveKid(gi, ki, 1));
                                }
                                if ki > 0
                                    && small_button(
                                        ui,
                                        nooksill_core::i18n::t("Move earlier"),
                                        nooksill_core::i18n::t(
                                            "Move one slot earlier in the group",
                                        ),
                                    )
                                {
                                    ctx.out.command = Some(Command::MoveKid(gi, ki, -1));
                                }
                            });
                        });
                    }
                }
                ui.add_space(6.0);
            }
        },
    );
}

/// Creation: group, separator, trash.
fn create_card(ctx: &mut Ctx<'_>, ui: &mut Ui) {
    card(ctx, ui, nooksill_core::i18n::t("New"), "", |ctx, ui| {
        ui.horizontal_wrapped(|ui| {
            if small_button(
                ui,
                nooksill_core::i18n::t("New group…"),
                nooksill_core::i18n::t("Create an empty group, then move items into it"),
            ) {
                ctx.out.command = Some(Command::NewGroup);
            }
            if small_button(
                ui,
                nooksill_core::i18n::t("Add separator"),
                nooksill_core::i18n::t("Append a separator to the bar"),
            ) {
                ctx.out.command = Some(Command::AddSeparator);
            }
            if small_button(
                ui,
                nooksill_core::i18n::t("Add Recycle Bin"),
                nooksill_core::i18n::t("Add a Recycle Bin entry"),
            ) {
                ctx.out.command = Some(Command::AddTrash);
            }
            if small_button(
                ui,
                nooksill_core::i18n::t("Add Launchpad"),
                nooksill_core::i18n::t("Restore the Launchpad icon on the bar"),
            ) {
                ctx.out.command = Some(Command::AddLaunchpad);
            }
        });
    });
}

/// Display name of an item, falling back to the kind tag.
fn display_name(item: &Item) -> String {
    if item.name.is_empty() {
        kind_tag(item.kind).to_owned()
    } else {
        item.name.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::neighbor;
    use crate::pages::LibIcon;
    use nooksill_core::item::{Item, ItemKind};

    #[test]
    fn separator_neighbours_follow_bar_order() {
        let items = vec![
            Item::new(ItemKind::File, "左", "a.exe"),
            Item::new(ItemKind::Separator, "", ""),
            Item::new(ItemKind::File, "右", "b.exe"),
        ];
        let icons: Vec<LibIcon> = items
            .iter()
            .map(|item| LibIcon {
                name: item.name.clone(),
                path: String::new(),
                tex: None,
            })
            .collect();

        assert_eq!(
            neighbor(&items, &icons, 0).map(|(name, _)| name),
            Some("左")
        );
        assert_eq!(
            neighbor(&items, &icons, 2).map(|(name, _)| name),
            Some("右")
        );
        assert!(neighbor(&items, &icons, 3).is_none());
    }
}
