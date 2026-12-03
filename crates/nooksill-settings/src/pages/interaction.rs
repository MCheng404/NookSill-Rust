//! Interaction page: hover zoom, folder fan, animation, context menu, delays.

use egui::Ui;
use nooksill_core::config::Key;

use super::options::PREVIEW_MODE_OPTS;
use super::widgets::{card, combo, slider, toggle, Ctx};

pub(super) fn page(ctx: &mut Ctx<'_>, ui: &mut Ui) {
    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Dock interaction"),
        "",
        |ctx, ui| {
            toggle(
                ctx,
                ui,
                Key::Zoom,
                nooksill_core::i18n::t("Zoom icons on hover"),
                "",
            );
            toggle(
                ctx,
                ui,
                Key::FolderFan,
                nooksill_core::i18n::t("Fan folders out on click"),
                nooksill_core::i18n::t("List recent files like macOS; click one to open it"),
            );
            toggle(
                ctx,
                ui,
                Key::FOLDER_GRID,
                nooksill_core::i18n::t("Open folders as a grid"),
                nooksill_core::i18n::t("A folder can override this in its own menu"),
            );
            toggle(
                ctx,
                ui,
                Key::FOLDER_HOVER,
                nooksill_core::i18n::t("Open folders on hover"),
                nooksill_core::i18n::t("Rest for about 0.2 seconds on a folder"),
            );
            // Grid chrome is only read when folders open as a grid; with the
            // list layout these three sliders move nothing.
            if ctx.cfg.get_i32(Key::FOLDER_GRID) != 0 {
                slider(
                    ctx,
                    ui,
                    Key::GRID_OP,
                    nooksill_core::i18n::t("Folder grid opacity"),
                    " %",
                );
                slider(
                    ctx,
                    ui,
                    Key::GRID_RAD,
                    nooksill_core::i18n::t("Folder grid corner radius"),
                    " px",
                );
                slider(
                    ctx,
                    ui,
                    Key::GRID_BLUR,
                    nooksill_core::i18n::t("Folder grid blur"),
                    " %",
                );
            }
            toggle(
                ctx,
                ui,
                Key::SEP_SCALE,
                nooksill_core::i18n::t("Drag a separator vertically to resize the Dock"),
                nooksill_core::i18n::t(
                    "Drag the line between icons to scale icon and zoom sizes together",
                ),
            );
        },
    );

    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Window preview on hover"),
        "",
        |ctx, ui| {
            toggle(
                ctx,
                ui,
                Key::Preview,
                nooksill_core::i18n::t("Preview windows on hover"),
                nooksill_core::i18n::t("Apps with several windows use a taskbar-style preview"),
            );
            combo(
                ctx,
                ui,
                Key::PREVIEW_MODE,
                nooksill_core::i18n::t("Window preview mode"),
                PREVIEW_MODE_OPTS,
            );
            slider(
                ctx,
                ui,
                Key::PREVIEW_DELAY,
                nooksill_core::i18n::t("Preview delay"),
                " ms",
            );
        },
    );

    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Animation"),
        "",
        |ctx, ui| {
            toggle(
                ctx,
                ui,
                Key::Bounce,
                nooksill_core::i18n::t("Bounce when launching an app"),
                "",
            );
        },
    );

    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Context menu"),
        "",
        |ctx, ui| {
            toggle(
                ctx,
                ui,
                Key::CLICK_TOGGLE,
                nooksill_core::i18n::t("Click a running app = minimise / restore"),
                nooksill_core::i18n::t("Clicking the front window again sends it back to the Dock"),
            );
            toggle(
                ctx,
                ui,
                Key::MN_AUTO,
                nooksill_core::i18n::t("Show the autostart switch in the context menu"),
                "",
            );
            toggle(
                ctx,
                ui,
                Key::MN_NOTES,
                nooksill_core::i18n::t("Show the Notes switch in the context menu"),
                "",
            );
            toggle(
                ctx,
                ui,
                Key::MN_ADD,
                nooksill_core::i18n::t("Show new-item entries on empty-space right click"),
                "",
            );
        },
    );

    // Reveal delays drive show/hide, which Always visible mode never runs.
    if ctx.cfg.get_i32(Key::Mode) != 0 {
        card(
            ctx,
            ui,
            nooksill_core::i18n::t("Show / hide sensitivity · normal"),
            nooksill_core::i18n::t("Hiding waits for the cursor to leave; showing waits for it to stay. Higher values stop edge flicker; milliseconds"),
            |ctx, ui| {
                slider(ctx, ui, Key::HIDE_DELAY, nooksill_core::i18n::t("Hide delay after leaving"), " ms");
                slider(ctx, ui, Key::SHOW_DELAY, nooksill_core::i18n::t("Show delay when hidden"), " ms");
            },
        );
        card(
            ctx,
            ui,
            nooksill_core::i18n::t("Show / hide sensitivity · maximised windows"),
            nooksill_core::i18n::t("A maximised window sits on the screen edge and is easy to hit by accident; use longer delays here, in milliseconds"),
            |ctx, ui| {
                slider(ctx, ui, Key::HIDE_DELAY_MAX, nooksill_core::i18n::t("Hide delay after leaving"), " ms");
                slider(ctx, ui, Key::SHOW_DELAY_MAX, nooksill_core::i18n::t("Show delay when hidden"), " ms");
            },
        );
    }
}
