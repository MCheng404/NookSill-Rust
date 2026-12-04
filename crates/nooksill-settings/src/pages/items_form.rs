//! Edit form for one Dock item: text fields, group combo and icon actions.

use egui::{Id, RichText, Sense, Ui};
use nooksill_core::item::{Item, ItemKind};

use super::widgets::{small_button, Ctx};
use super::{Command, ItemEdit};
use crate::text_field::{text_field, FieldOpts, FIELD_H};

/// Enter edit mode, copying the current values into the buffers.
pub(super) fn begin_edit(ctx: &mut Ctx<'_>, index: usize, item: &Item) {
    ctx.state.editing = Some(index);
    ctx.state.edit_name = item.name.clone();
    ctx.state.edit_path = item.path.clone();
    ctx.state.edit_args = item.args.clone();
    ctx.state.edit_group = None;
}

/// Edit form: name, path, arguments and target group.
pub(super) fn edit_form(ctx: &mut Ctx<'_>, ui: &mut Ui, index: usize, item: &Item) {
    let groups: Vec<(usize, String)> = ctx
        .state
        .items
        .iter()
        .enumerate()
        .filter(|(i, it)| it.kind == ItemKind::Group && *i != index)
        .map(|(i, it)| (i, it.name.clone()))
        .collect();

    ui.push_id(index, |ui| {
        egui::Grid::new("item-edit")
            .num_columns(2)
            .spacing([10.0, 8.0])
            .show(ui, |ui| {
                ui.label(nooksill_core::i18n::t("Name"));
                let w = ui.available_width().max(140.0);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(w, FIELD_H), Sense::hover());
                text_field(
                    ui,
                    rect,
                    Id::unique("item-edit-name"),
                    &mut ctx.state.edit_name,
                    &FieldOpts {
                        hint: nooksill_core::i18n::t("Shown in the hover bubble and group panel"),
                        ..FieldOpts::default()
                    },
                );
                ui.end_row();

                let position_label = ui.label(nooksill_core::i18n::t("Position"));
                let total = ctx.state.items.len().max(1);
                let mut order = index + 1;
                let value = ui
                    .add(egui::DragValue::new(&mut order).range(1..=total))
                    .labelled_by(position_label.id);
                let delta = order_delta(index, order);
                if value.changed() && delta != 0 {
                    ctx.out.command = Some(Command::MoveItem(index, delta));
                }
                ui.end_row();

                ui.label(nooksill_core::i18n::t("Target"));
                let w = ui.available_width().max(140.0);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(w, FIELD_H), Sense::hover());
                let path_hint = match item.kind {
                    ItemKind::Url => "https://example.com",
                    ItemKind::Trash => nooksill_core::i18n::t("The Recycle Bin needs no target"),
                    _ => nooksill_core::i18n::t("Program path or folder path"),
                };
                text_field(
                    ui,
                    rect,
                    Id::unique("item-edit-path"),
                    &mut ctx.state.edit_path,
                    &FieldOpts {
                        hint: path_hint,
                        ..FieldOpts::default()
                    },
                );
                ui.end_row();

                ui.label(nooksill_core::i18n::t("Arguments"));
                let w = ui.available_width().max(140.0);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(w, FIELD_H), Sense::hover());
                text_field(
                    ui,
                    rect,
                    Id::unique("item-edit-args"),
                    &mut ctx.state.edit_args,
                    &FieldOpts {
                        hint: nooksill_core::i18n::t("Extra command-line arguments (optional)"),
                        ..FieldOpts::default()
                    },
                );
                ui.end_row();

                let group_label = ui.label(nooksill_core::i18n::t("Assign to group"));
                egui::ComboBox::from_id_salt("item-edit-group")
                    .selected_text(match ctx.state.edit_group {
                        None => nooksill_core::i18n::t("Keep on the bar").to_owned(),
                        Some(g) => groups.iter().find(|(i, _)| *i == g).map_or_else(
                            || nooksill_core::i18n::t("Keep on the bar").to_owned(),
                            |(_, n)| n.clone(),
                        ),
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut ctx.state.edit_group,
                            None,
                            nooksill_core::i18n::t("Keep on the bar"),
                        );
                        for (i, name) in &groups {
                            ui.selectable_value(&mut ctx.state.edit_group, Some(*i), name);
                        }
                    })
                    .response
                    // AccessKit does not adopt the adjacent label as the
                    // widget name, so screen readers and kittest need this.
                    .labelled_by(group_label.id);
                ui.end_row();
            });

        // Icon row stays outside the Grid: a path plus two buttons would widen
        // column two, and the other rows' `available_width() - 60` would go
        // negative on the next frame and panic.
        //
        // The picker filters to shell icon formats; other still images still
        // decode through WIC when chosen explicitly.
        ui.horizontal(|ui| {
            ui.label(nooksill_core::i18n::t("Icon:"));
            let shown = if item.icon_src.is_empty() {
                nooksill_core::i18n::t("Default icon").to_owned()
            } else {
                let short: String = item
                    .icon_src
                    .chars()
                    .rev()
                    .take(20)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                format!("…{short}")
            };
            ui.label(RichText::new(shown).small().weak());
            if small_button(
                ui,
                nooksill_core::i18n::t("Change…"),
                nooksill_core::i18n::t("Pick an .ico / .exe / .dll as the icon"),
            ) {
                ctx.out.command = Some(Command::PickIcon(index));
            }
            if !item.icon_src.is_empty()
                && small_button(
                    ui,
                    nooksill_core::i18n::t("Reset to default"),
                    nooksill_core::i18n::t("Clear the custom icon"),
                )
            {
                ctx.out.command = Some(Command::ResetIcon(index));
            }
        });

        ui.horizontal(|ui| {
            if small_button(
                ui,
                nooksill_core::i18n::t("Save"),
                nooksill_core::i18n::t("Write this item back"),
            ) {
                let edit = ItemEdit {
                    name: ctx.state.edit_name.trim().to_owned(),
                    path: ctx.state.edit_path.trim().to_owned(),
                    args: ctx.state.edit_args.trim().to_owned(),
                    group: ctx.state.edit_group,
                };
                ctx.out.command = Some(Command::EditItem(index, edit));
                ctx.state.editing = None;
            }
            if small_button(
                ui,
                nooksill_core::i18n::t("Cancel"),
                nooksill_core::i18n::t("Discard changes"),
            ) {
                ctx.state.editing = None;
            }
        });
    });
    ui.add_space(8.0);
}

/// Delta needed to move `index` to the 1-based `order` shown in the form.
fn order_delta(index: usize, order: usize) -> i32 {
    order as i32 - 1 - index as i32
}

#[cfg(test)]
mod tests {
    use super::order_delta;

    #[test]
    fn order_input_maps_to_move_item_delta() {
        assert_eq!(order_delta(0, 3), 2);
        assert_eq!(order_delta(3, 1), -3);
        assert_eq!(order_delta(2, 3), 0);
    }
}
