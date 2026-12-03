//! Effect page: ambient smoke and reflection, both bar visual effects.

use egui::Ui;
use nooksill_core::config::Key;

use super::options::{
    SMOKE_COLOR2_OPTS, SMOKE_COLOR_OPTS, SMOKE_DENSITY_OPTS, SMOKE_OPACITY_OPTS, SMOKE_REACH_OPTS,
    SMOKE_SPEED_OPTS, SMOKE_THICK_OPTS,
};
use super::widgets::{card, combo, slider, toggle, Ctx};

pub(super) fn page(ctx: &mut Ctx<'_>, ui: &mut Ui) {
    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Ambient smoke"),
        nooksill_core::i18n::t("Ambient smoke around the bar."),
        |ctx, ui| {
            // The long porting note belongs to the row tooltip, not the card
            // header: two wrapped lines there buried the controls.
            toggle(
                ctx,
                ui,
                Key::SMOKE,
                nooksill_core::i18n::t("Enable ambient smoke"),
                nooksill_core::i18n::t("Ported from Windhawk's Taskbar Smoke: a real fluid simulation that rises, curls and yields to the cursor. Only enabled while docked at the bottom, as the original was tuned for the taskbar; at the top edge the smoke would rise off-screen."),
            );
            combo(
                ctx,
                ui,
                Key::SMOKE_COLOR,
                nooksill_core::i18n::t("Primary colour"),
                SMOKE_COLOR_OPTS,
            );
            combo(
                ctx,
                ui,
                Key::SMOKE_COLOR2,
                nooksill_core::i18n::t("Second colour"),
                SMOKE_COLOR2_OPTS,
            );
            combo(
                ctx,
                ui,
                Key::SMOKE_OPACITY,
                nooksill_core::i18n::t("Opacity"),
                SMOKE_OPACITY_OPTS,
            );
            combo(
                ctx,
                ui,
                Key::SMOKE_TONE,
                nooksill_core::i18n::t("Tone"),
                &[(0, "Smoke (dark)"), (1, "Glow (bright)")],
            );
            toggle(
                ctx,
                ui,
                Key::SMOKE_CLOUDS,
                nooksill_core::i18n::t("Rising puffs"),
                "",
            );
        },
    );

    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Smoke feel"),
        nooksill_core::i18n::t("Density and speed drive the fluid directly; thickness also sets how far the glow reaches past the bar."),
        |ctx, ui| {
            combo(ctx, ui, Key::SMOKE_DENSITY, nooksill_core::i18n::t("Density"), SMOKE_DENSITY_OPTS);
            combo(ctx, ui, Key::SMOKE_SPEED, nooksill_core::i18n::t("Speed"), SMOKE_SPEED_OPTS);
            combo(ctx, ui, Key::SMOKE_THICK, nooksill_core::i18n::t("Glow thickness"), SMOKE_THICK_OPTS);
            combo(
                ctx,
                ui,
                Key::SMOKE_MOUSE,
                nooksill_core::i18n::t("Mouse response"),
                &[(0, "Off"), (1, "Soft"), (2, "Strong")],
            );
            combo(ctx, ui, Key::SMOKE_REACH, nooksill_core::i18n::t("Mouse reach"), SMOKE_REACH_OPTS);
        },
    );

    // Reflection is a bar effect, not a widget; keeping it here next to the
    // other visual effects stops the Widgets page from mixing two concerns.
    card(
        ctx,
        ui,
        nooksill_core::i18n::t("Reflection"),
        nooksill_core::i18n::t("Only effective when docked at the bottom"),
        |ctx, ui| {
            toggle(
                ctx,
                ui,
                Key::Reflect,
                nooksill_core::i18n::t("Icon reflection"),
                "",
            );
            slider(
                ctx,
                ui,
                Key::REFL_SIZE,
                nooksill_core::i18n::t("Reflection size"),
                " %",
            );
            slider(
                ctx,
                ui,
                Key::REFL_GAP,
                nooksill_core::i18n::t("Reflection gap"),
                " px",
            );
            slider(
                ctx,
                ui,
                Key::REFL_OPACITY,
                nooksill_core::i18n::t("Reflection opacity"),
                " %",
            );
        },
    );
}
