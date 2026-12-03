//! General page: startup, locking, hotkey and data folder.

use egui::{RichText, Ui};
use nooksill_core::config::Key;
use nooksill_core::hotkey::Hotkey;

use super::options::UI_THEME_OPTS;
use super::widgets::{button, card, combo, row, switch_row, toggle, Ctx};
use super::Command;
use crate::text_field::{text_field, FieldOpts, FIELD_H};

pub(super) fn page(ctx: &mut Ctx<'_>, ui: &mut Ui) {
    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Startup & General"),
        "",
        |ctx, ui| {
            // Autostart has no config key: the value is the registry's truth and
            // only a command leaves here, so the config is never marked dirty.
            let before = ctx.state.auto_start;
            if let Some(auto) = switch_row(
                ui,
                ctx.state,
                nooksill_core::i18n::t("Launch at sign-in"),
                nooksill_core::i18n::t("Shows the real state from the registry"),
                before,
            ) {
                ctx.state.auto_start = auto;
                ctx.out.command = Some(Command::ToggleAutostart(auto));
            }

            toggle(
                ctx,
                ui,
                Key::Lock,
                nooksill_core::i18n::t("Lock Dock layout"),
                nooksill_core::i18n::t("Prevent accidental dragging and removal"),
            );
            toggle(
                ctx,
                ui,
                Key::ShowRunning,
                nooksill_core::i18n::t("Show unpinned running apps"),
                nooksill_core::i18n::t(
                    "Show running apps after the separator; drag one in to pin it",
                ),
            );
            toggle(
                ctx,
                ui,
                Key::Hotkey,
                nooksill_core::i18n::t("Global hotkey"),
                nooksill_core::i18n::t("Show or hide the Dock at any time"),
            );
            hotkey_field(ctx, ui, HotkeySlot::Toggle);
            hotkey_field(ctx, ui, HotkeySlot::Launchpad);
            // Win+L is reserved by Windows; the fallback is a system limit,
            // not a config choice, so it stays a note rather than a field.
            ui.label(
                RichText::new(nooksill_core::i18n::fmt(
                    "Launchpad hotkey: {0} (Win+L is reserved by Windows; falls back to Ctrl+Alt+L)",
                    &[ctx.cfg.hotkey_launchpad.display().as_str()],
                ))
                .small()
                .weak(),
            );
            toggle(
                ctx,
                ui,
                Key::WebAppMode,
                nooksill_core::i18n::t("Open web pages in app windows"),
                nooksill_core::i18n::t("Use the --app mode of Edge or Chrome"),
            );
        },
    );

    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Settings window"),
        "",
        |ctx, ui| {
            combo(
                ctx,
                ui,
                Key::UiTheme,
                nooksill_core::i18n::t("Settings window theme"),
                UI_THEME_OPTS,
            );
            // Scales fonts, buttons, row heights and card gaps through egui's ppp;
            // the host rebuilds the window in place rather than reopening it.
            combo(
                ctx,
                ui,
                Key::UI_SCALE,
                nooksill_core::i18n::t("UI scale"),
                &[
                    (0, "Follow system"),
                    (100, "100%"),
                    (110, "110%"),
                    (125, "125%"),
                    (150, "150%"),
                    (175, "175%"),
                    (200, "200%"),
                ],
            );
            super::widgets::row(
                ui,
                ctx.state,
                nooksill_core::i18n::t("Language"),
                nooksill_core::i18n::t("System default follows the OS display language"),
                |ui, id| {
                    let before = ctx.cfg.language.clone();
                    let mut cur = before.clone();
                    let display = if cur.is_empty() {
                        nooksill_core::i18n::t("System default").to_owned()
                    } else {
                        nooksill_core::i18n::Language::from_tag(&cur)
                            .map_or_else(|| cur.clone(), |lang| lang.localized_name().to_owned())
                    };
                    egui::ComboBox::from_id_salt("ui_language")
                        .selected_text(display)
                        .width(180.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut cur,
                                String::new(),
                                nooksill_core::i18n::t("System default"),
                            );
                            for lang in nooksill_core::i18n::Language::ALL {
                                ui.selectable_value(
                                    &mut cur,
                                    lang.tag().to_owned(),
                                    lang.localized_name(),
                                );
                            }
                        })
                        .response
                        .labelled_by(id);
                    if cur != before {
                        ctx.cfg.language = cur;
                        ctx.out.changed = true;
                    }
                },
            );
        },
    );

    card(ctx, ui, nooksill_core::i18n::t("Data"), "", |ctx, ui| {
        ui.horizontal(|ui| {
            ui.label(nooksill_core::i18n::t("Config folder"));
            ui.monospace(&ctx.state.config_dir);
        });
        ui.add_space(4.0);
        button(
            ctx,
            ui,
            nooksill_core::i18n::t("Open config folder"),
            Command::OpenConfigDir,
        );
    });
}

/// Which of the two global hotkeys a row edits.
#[derive(Clone, Copy)]
enum HotkeySlot {
    Toggle,
    Launchpad,
}

/// One hotkey row: text field, parse on change, normalize on success.
///
/// A key-recording widget cannot capture `Win`: egui's `Modifiers` has no
/// Windows-key flag, so the `Win+L` default would be unrepresentable.
fn hotkey_field(ctx: &mut Ctx<'_>, ui: &mut Ui, slot: HotkeySlot) {
    if !ctx.state.hotkey_loaded {
        ctx.state.hotkey_toggle_input = ctx.cfg.hotkey_combo.display();
        ctx.state.hotkey_launchpad_input = ctx.cfg.hotkey_launchpad.display();
        ctx.state.hotkey_loaded = true;
    }
    let (label, note, id, mut value) = match slot {
        HotkeySlot::Toggle => (
            nooksill_core::i18n::t("Toggle hotkey"),
            nooksill_core::i18n::t("Modifier plus a key, e.g. Ctrl+Alt+D"),
            egui::Id::unique("hotkey-toggle"),
            ctx.cfg.hotkey_combo,
        ),
        HotkeySlot::Launchpad => (
            nooksill_core::i18n::t("Launchpad hotkey"),
            nooksill_core::i18n::t("Modifier plus a key, e.g. Ctrl+Alt+D"),
            egui::Id::unique("hotkey-launchpad"),
            ctx.cfg.hotkey_launchpad,
        ),
    };
    let (mut text, mut error) = match slot {
        HotkeySlot::Toggle => (
            ctx.state.hotkey_toggle_input.clone(),
            ctx.state.hotkey_error,
        ),
        HotkeySlot::Launchpad => (
            ctx.state.hotkey_launchpad_input.clone(),
            ctx.state.hotkey_launchpad_error,
        ),
    };
    let changed = row(ui, ctx.state, label, note, |ui, label_id| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(180.0, FIELD_H), egui::Sense::hover());
        text_field(
            ui,
            rect,
            id,
            &mut text,
            &FieldOpts {
                hint: "Ctrl+Alt+D",
                clearable: true,
                label: Some(label_id),
                ..FieldOpts::default()
            },
        )
    });
    if changed {
        if let Some(hk) = Hotkey::parse(&text) {
            value = hk;
            text = hk.display();
            error = false;
            if matches!(slot, HotkeySlot::Toggle) {
                ctx.state.hotkey_conflict = false;
            }
            ctx.out.changed = true;
        } else {
            error = true;
        }
    }
    match slot {
        HotkeySlot::Toggle => {
            ctx.cfg.hotkey_combo = value;
            ctx.state.hotkey_toggle_input = text;
            ctx.state.hotkey_error = error;
        }
        HotkeySlot::Launchpad => {
            ctx.cfg.hotkey_launchpad = value;
            ctx.state.hotkey_launchpad_input = text;
            ctx.state.hotkey_launchpad_error = error;
        }
    }
    if error {
        let message = if matches!(slot, HotkeySlot::Toggle) && ctx.state.hotkey_conflict {
            nooksill_core::i18n::fmt("Hotkey unavailable: {0}", &[value.display().as_str()])
        } else {
            nooksill_core::i18n::t("Invalid hotkey; use e.g. Ctrl+Alt+D").to_owned()
        };
        ui.colored_label(ui.visuals().error_fg_color, message);
    }
}
