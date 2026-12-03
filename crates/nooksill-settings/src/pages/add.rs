//! Add page: new items, import and export, reset.

use egui::{Id, Sense, Ui};

use super::widgets::{button, card, Ctx};
use super::Command;
use crate::text_field::{text_field, FieldOpts, FIELD_H};

pub(super) fn page(ctx: &mut Ctx<'_>, ui: &mut Ui) {
    card(ctx, ui, nooksill_core::i18n::t("Add"), "", |ctx, ui| {
        ui.horizontal_wrapped(|ui| {
            button(
                ctx,
                ui,
                nooksill_core::i18n::t("Add app / file…"),
                Command::AddFile,
            );
            button(
                ctx,
                ui,
                nooksill_core::i18n::t("Add folder…"),
                Command::AddFolder,
            );
            button(
                ctx,
                ui,
                nooksill_core::i18n::t("New app group"),
                Command::NewGroup,
            );
            button(
                ctx,
                ui,
                nooksill_core::i18n::t("Add Notes"),
                Command::AddNote,
            );
            button(
                ctx,
                ui,
                nooksill_core::i18n::t("Add Recycle Bin"),
                Command::AddTrash,
            );
            button(
                ctx,
                ui,
                nooksill_core::i18n::t("Add Launchpad"),
                Command::AddLaunchpad,
            );
            button(
                ctx,
                ui,
                nooksill_core::i18n::t("Add separator"),
                Command::AddSeparator,
            );
        });
    });

    // Inline field instead of a modal: the settings window is already in
    // front, and Enter submits.
    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Add web app"),
        nooksill_core::i18n::t("The URL opens in an app window or the default browser."),
        |ctx, ui| {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 92.0).max(160.0);
                let field_id = Id::unique("add-url-field");
                // Read focus before the field draws: a single-line `TextEdit`
                // surrenders focus on the Enter that submits.
                let focused = ui.memory(|m| m.has_focus(field_id));
                let (rect, _) = ui.allocate_exact_size(egui::vec2(width, FIELD_H), Sense::hover());
                text_field(
                    ui,
                    rect,
                    field_id,
                    &mut ctx.state.url_input,
                    &FieldOpts {
                        hint: "https://example.com",
                        clearable: true,
                        ..FieldOpts::default()
                    },
                );
                let ready = !ctx.state.url_input.trim().is_empty();
                // The button keeps its slot while empty: adding and removing it
                // would shift the row on every keystroke. An empty submit is a
                // no-op, and a command queued by an earlier card survives.
                let queued = ctx.out.command.take();
                button(ctx, ui, nooksill_core::i18n::t("Add"), Command::AddUrl);
                match ctx.out.command.take() {
                    Some(_) if !ready => ctx.out.command = queued,
                    other => ctx.out.command = other.or(queued),
                }
                if ready && focused && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    ctx.out.command = Some(Command::AddUrl);
                    ui.memory_mut(|m| m.surrender_focus(field_id));
                }
            });
        },
    );

    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Import & export"),
        nooksill_core::i18n::t("Exports the whole ini, including items and groups."),
        |ctx, ui| {
            ui.horizontal(|ui| {
                button(
                    ctx,
                    ui,
                    nooksill_core::i18n::t("Export full config…"),
                    Command::ExportAll,
                );
                button(
                    ctx,
                    ui,
                    nooksill_core::i18n::t("Import config…"),
                    Command::Import,
                );
            });
        },
    );

    card(ctx, ui, nooksill_core::i18n::t("Reset"), "", |ctx, ui| {
        button(
            ctx,
            ui,
            nooksill_core::i18n::t("Restore defaults"),
            Command::ResetDefaults,
        );
    });
}
