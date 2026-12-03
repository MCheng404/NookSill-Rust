//! Appearance page: size, background, colours, borders.

use egui::{RichText, Ui};
use nooksill_core::config::Key;

use super::options::{BG_OPTS, FROST_MODE_OPTS, MENU_THEME_OPTS, RIM_OPTS, THEME_OPTS};
use super::widgets::{accent_row, card, color_row, combo, slider, toggle, Ctx};

/// A quiet explanatory line under a row.
pub(super) fn note(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .small()
            .color(ui.visuals().weak_text_color()),
    );
}

pub(super) fn page(ctx: &mut Ctx<'_>, ui: &mut Ui) {
    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Accent colour"),
        "",
        |ctx, ui| {
            accent_row(ctx, ui);
            toggle(
                ctx,
                ui,
                Key::UI_ACCENT_DOCK,
                nooksill_core::i18n::t("Apply to the Dock bar"),
                nooksill_core::i18n::t("Use the accent in the bar gradient and running dots"),
            );
            toggle(
                ctx,
                ui,
                Key::UI_ACCENT_DOCK_ICONS,
                nooksill_core::i18n::t("Apply accent to Dock icons"),
                nooksill_core::i18n::t(
                    "Tint the Start and Launchpad icon plates; off falls back to blue",
                ),
            );
            toggle(
                ctx,
                ui,
                Key::UI_ACCENT_CC_ICONS,
                nooksill_core::i18n::t("Apply accent to Control Center icons"),
                nooksill_core::i18n::t("Tint tile outlines; off uses a neutral foreground"),
            );
            color_row(
                ctx,
                ui,
                Key::UI_DANGER,
                nooksill_core::i18n::t("Warning colour"),
                nooksill_core::i18n::t(
                    "Weekend dates, solar terms and Delete. Independent of the accent",
                ),
            );
            color_row(
                ctx,
                ui,
                Key::UI_SUCCESS,
                nooksill_core::i18n::t("Running colour"),
                nooksill_core::i18n::t("The dot marking a running app inside a group"),
            );
        },
    );

    card(ctx, ui, nooksill_core::i18n::t("Size"), "", |ctx, ui| {
        slider(
            ctx,
            ui,
            Key::IconSize,
            nooksill_core::i18n::t("Icon size"),
            " px",
        );
        slider(
            ctx,
            ui,
            Key::ZoomSize,
            nooksill_core::i18n::t("Hovered icon size"),
            " px",
        );
        slider(
            ctx,
            ui,
            Key::Spacing,
            nooksill_core::i18n::t("Icon spacing"),
            " px",
        );
        slider(
            ctx,
            ui,
            Key::Padding,
            nooksill_core::i18n::t("Bar padding (bar height)"),
            " px",
        );
        slider(
            ctx,
            ui,
            Key::Radius,
            nooksill_core::i18n::t("Bar corner radius"),
            " px",
        );
    });

    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Background"),
        nooksill_core::i18n::t(
            "One material, one blur and one glow for the bar and every frosted popup.",
        ),
        |ctx, ui| {
            combo(
                ctx,
                ui,
                Key::Theme,
                nooksill_core::i18n::t("Dock theme"),
                THEME_OPTS,
            );
            combo(
                ctx,
                ui,
                Key::BgMode,
                nooksill_core::i18n::t("Background material"),
                BG_OPTS,
            );
            slider(
                ctx,
                ui,
                Key::Opacity,
                nooksill_core::i18n::t("Opacity"),
                " %",
            );
            combo(
                ctx,
                ui,
                Key::FROST_MODE,
                nooksill_core::i18n::t("Frost implementation"),
                FROST_MODE_OPTS,
            );
            note(
                ui,
                nooksill_core::i18n::t(
                    "How the blurred background reaches the window. Capture keeps every blur and edge setting.",
                ),
            );
            // The host backdrop is blurred by DWM, so our radius, glow and rim
            // have nothing left to act on. Hiding them is the point: a slider
            // that moves and changes nothing is worse than no slider.
            if ctx.cfg.get_i32(Key::FROST_MODE) == 2 {
                note(
                    ui,
                    nooksill_core::i18n::t(
                        "The system supplies the blur, so frost blur, glow and glass edge no longer apply.",
                    ),
                );
            } else {
                slider(
                    ctx,
                    ui,
                    Key::Blur,
                    nooksill_core::i18n::t("Frost blur strength"),
                    "",
                );
                slider(
                    ctx,
                    ui,
                    Key::GLOW_STRENGTH,
                    nooksill_core::i18n::t("Frost glow"),
                    " %",
                );
                combo(
                    ctx,
                    ui,
                    Key::RIM_STYLE,
                    nooksill_core::i18n::t("Glass edge"),
                    RIM_OPTS,
                );
                // Only the custom style reads these three; a preset would make
                // the sliders look effective while the preset kept overriding
                // them.
                if ctx.cfg.get_i32(Key::RIM_STYLE) == 3 {
                    slider(
                        ctx,
                        ui,
                        Key::RIM_WIDTH,
                        nooksill_core::i18n::t("Edge width"),
                        " pt",
                    );
                    slider(
                        ctx,
                        ui,
                        Key::RIM_BEND,
                        nooksill_core::i18n::t("Edge refraction"),
                        " pt",
                    );
                    slider(
                        ctx,
                        ui,
                        Key::RIM_DARK,
                        nooksill_core::i18n::t("Edge shading"),
                        " %",
                    );
                }
            }
            slider(
                ctx,
                ui,
                Key::PANEL_OPACITY,
                nooksill_core::i18n::t("Panel opacity"),
                " %",
            );
            slider(
                ctx,
                ui,
                Key::PANEL_OVERLAY,
                nooksill_core::i18n::t("Panel overlay"),
                " %",
            );
            toggle(
                ctx,
                ui,
                Key::Border,
                nooksill_core::i18n::t("Show bar border"),
                "",
            );
            toggle(
                ctx,
                ui,
                Key::AccentTone,
                nooksill_core::i18n::t("Follow the Windows accent (solid / gradient)"),
                nooksill_core::i18n::t("Generate a Material You palette from the Windows accent"),
            );
        },
    );

    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Border & menu"),
        "",
        |ctx, ui| {
            slider(
                ctx,
                ui,
                Key::BORDER_WIDTH,
                nooksill_core::i18n::t("Border width"),
                " px",
            );
            combo(
                ctx,
                ui,
                Key::MENU_THEME,
                nooksill_core::i18n::t("Context menu theme"),
                MENU_THEME_OPTS,
            );
            slider(
                ctx,
                ui,
                Key::MENU_OP,
                nooksill_core::i18n::t("Context menu opacity"),
                " %",
            );
            slider(
                ctx,
                ui,
                Key::MENU_BLUR,
                nooksill_core::i18n::t("Context menu blur"),
                " %",
            );
        },
    );
}
