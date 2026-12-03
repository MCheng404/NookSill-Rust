//! Widgets page: clock, widget strip, widget look and related utilities.

use egui::Ui;
use nooksill_core::config::Key;

use super::options::{
    BROWSER_OPTS, CLOCK_SHOW_OPTS, DATE_FMT_OPTS, TRAY_APPS_LAYOUT_OPTS, TRAY_LIST_OVERFLOW_OPTS,
    WIDGET_THEME_OPTS,
};
use super::widgets::{button, card, color_row, combo, slider, toggle, Ctx};
use super::Command;

pub(super) fn page(ctx: &mut Ctx<'_>, ui: &mut Ui) {
    card(ctx, ui, nooksill_core::i18n::t("Clock"), "", |ctx, ui| {
        toggle(
            ctx,
            ui,
            Key::Clock,
            nooksill_core::i18n::t("Show time and date on the right of the Dock"),
            nooksill_core::i18n::t("Refreshes every 30 seconds at almost no cost"),
        );
        // Clock details sit right under the switch that owns them.
        combo(
            ctx,
            ui,
            Key::CLOCK_SHOW,
            nooksill_core::i18n::t("Clock content"),
            CLOCK_SHOW_OPTS,
        );
        combo(
            ctx,
            ui,
            Key::DATE_FMT,
            nooksill_core::i18n::t("Date format"),
            DATE_FMT_OPTS,
        );
        toggle(
            ctx,
            ui,
            Key::CLOCK_WEEK,
            nooksill_core::i18n::t("Show weekday"),
            "",
        );
        toggle(
            ctx,
            ui,
            Key::CLOCK_SEC,
            nooksill_core::i18n::t("Show seconds"),
            nooksill_core::i18n::t("Refreshes every second with a small cost"),
        );
    });

    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Widgets"),
        nooksill_core::i18n::t(
            "The strip on the right of the Dock. Each widget has its own switch.",
        ),
        |ctx, ui| {
            toggle(
                ctx,
                ui,
                Key::CTRL_CENTER,
                nooksill_core::i18n::t("Control Center"),
                "",
            );
            toggle(
                ctx,
                ui,
                Key::RES_MON,
                nooksill_core::i18n::t("Resource Monitor"),
                "",
            );
            toggle(
                ctx,
                ui,
                Key::TOOL_W,
                nooksill_core::i18n::t("Timer / To-do"),
                "",
            );
            toggle(
                ctx,
                ui,
                Key::TRAY_W,
                nooksill_core::i18n::t("System tray widget"),
                nooksill_core::i18n::t("Show or hide the tray card on the widget strip"),
            );
            toggle(
                ctx,
                ui,
                Key::DESK_W,
                nooksill_core::i18n::t("Return to desktop widget"),
                nooksill_core::i18n::t(
                    "Click to show the desktop; click again to restore the windows",
                ),
            );
            toggle(
                ctx,
                ui,
                Key::IME_W,
                nooksill_core::i18n::t("Input method widget"),
                nooksill_core::i18n::t(
                    "Right-click for the on-screen keyboard, emoji panel and layouts",
                ),
            );
            combo(
                ctx,
                ui,
                Key::TRAY_APPS_LAYOUT,
                nooksill_core::i18n::t("Tray layout"),
                TRAY_APPS_LAYOUT_OPTS,
            );
            if ctx.cfg.get_i32(Key::TRAY_APPS_LAYOUT) == 0 {
                combo(
                    ctx,
                    ui,
                    Key::TRAY_LIST_OVERFLOW,
                    nooksill_core::i18n::t("List overflow"),
                    TRAY_LIST_OVERFLOW_OPTS,
                );
                slider(
                    ctx,
                    ui,
                    Key::TRAY_LIST_ROWS,
                    nooksill_core::i18n::t("List row limit (0 = all)"),
                    "",
                );
            }
            toggle(
                ctx,
                ui,
                Key::PANEL_DISMISS,
                nooksill_core::i18n::t("Dismiss by clicking outside"),
                nooksill_core::i18n::t("Applies to Calendar, Control Center, Resource Monitor and Timer; off means clicking the card again"),
            );
            super::widgets::row(
                ui,
                ctx.state,
                nooksill_core::i18n::t("Widget side"),
                "",
                |ui, id| {
                    let mut cur = ctx.cfg.get_i32(Key::W_SIDE);
                    egui::ComboBox::from_id_salt(Key::W_SIDE.name())
                        .selected_text(if cur == 0 {
                            nooksill_core::i18n::t("Right")
                        } else {
                            nooksill_core::i18n::t("Left")
                        })
                        .width(168.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut cur, 0, nooksill_core::i18n::t("Right"));
                            ui.selectable_value(&mut cur, 1, nooksill_core::i18n::t("Left"));
                        })
                        .response
                        .labelled_by(id);
                    if cur != ctx.cfg.get_i32(Key::W_SIDE) {
                        ctx.cfg.apply_i32(Key::W_SIDE, cur);
                        ctx.out.changed = true;
                    }
                },
            );
            super::widgets::row(
                ui,
                ctx.state,
                nooksill_core::i18n::t("Widget order"),
                "",
                |ui, id| {
                    let mut cur = ctx.cfg.get_i32(Key::W_ORDER);
                    egui::ComboBox::from_id_salt(Key::W_ORDER.name())
                        .selected_text(if cur == 0 {
                            nooksill_core::i18n::t("Clock first")
                        } else {
                            nooksill_core::i18n::t("Notifications first")
                        })
                        .width(168.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut cur, 0, nooksill_core::i18n::t("Clock first"));
                            ui.selectable_value(
                                &mut cur,
                                1,
                                nooksill_core::i18n::t("Notifications first"),
                            );
                        })
                        .response
                        .labelled_by(id);
                    if cur != ctx.cfg.get_i32(Key::W_ORDER) {
                        ctx.cfg.apply_i32(Key::W_ORDER, cur);
                        ctx.out.changed = true;
                    }
                },
            );
        },
    );

    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Utilities"),
        "",
        |ctx, ui| {
            combo(
                ctx,
                ui,
                Key::BROWSER,
                nooksill_core::i18n::t("Browser for web pages"),
                BROWSER_OPTS,
            );
            toggle(
                ctx,
                ui,
                Key::Notes,
                nooksill_core::i18n::t("Notes (click to jot down text)"),
                nooksill_core::i18n::t("Adds a Notes icon to the Dock"),
            );
            // Shortcut next to the switch: the dock icon alone is hard to find.
            button(
                ctx,
                ui,
                nooksill_core::i18n::t("Open Notes…"),
                Command::OpenNotes,
            );
        },
    );

    // Widget look lives with the widgets it styles, not with the Dock bar.
    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Widget appearance"),
        nooksill_core::i18n::t(
            "0 follows the bar. Card plate, radius and strip gap are independent.",
        ),
        |ctx, ui| {
            combo(
                ctx,
                ui,
                Key::WIDGET_THEME,
                nooksill_core::i18n::t("Widget theme"),
                WIDGET_THEME_OPTS,
            );
            slider(
                ctx,
                ui,
                Key::WIDGET_OPACITY,
                nooksill_core::i18n::t("Card opacity"),
                " %",
            );
            slider(
                ctx,
                ui,
                Key::WIDGET_RADIUS,
                nooksill_core::i18n::t("Card corner radius"),
                " px",
            );
            slider(
                ctx,
                ui,
                Key::WIDGET_GAP,
                nooksill_core::i18n::t("Strip member gap"),
                " px",
            );
            slider(
                ctx,
                ui,
                Key::W_DOCK_GAP,
                nooksill_core::i18n::t("Bar to widget gap"),
                " %",
            );
            toggle(
                ctx,
                ui,
                Key::W_OP_ON,
                nooksill_core::i18n::t("Custom widget strip opacity"),
                nooksill_core::i18n::t("Off follows the Dock bar opacity"),
            );
            if ctx.cfg.get_i32(Key::W_OP_ON) != 0 {
                slider(
                    ctx,
                    ui,
                    Key::W_OP,
                    nooksill_core::i18n::t("Widget strip opacity"),
                    " %",
                );
            }
            color_row(
                ctx,
                ui,
                Key::W_FILL_D,
                nooksill_core::i18n::t("Widget fill colour (dark mode)"),
                nooksill_core::i18n::t("Icons and primary text on widget cards"),
            );
            color_row(
                ctx,
                ui,
                Key::W_FILL_L,
                nooksill_core::i18n::t("Widget fill colour (light mode)"),
                nooksill_core::i18n::t("Icons and primary text on widget cards"),
            );
        },
    );

    super::panel_setup::page(ctx, ui);
    super::resmon_setup::page(ctx, ui);
}
