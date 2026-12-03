//! The control centre panel painter.

use super::*;

/// Off tiles use neutral ink; an accent hue alone is not a contrast cue.
fn tile_foreground(on: bool, primary: Color32) -> Color32 {
    if on {
        Color32::WHITE
    } else {
        primary
    }
}

/// Off labels use the same neutral ink as their glyph on frosted glass.
fn tile_label_color(on: bool, primary: Color32) -> Color32 {
    if on {
        Color32::from_rgba_unmultiplied(255, 255, 255, 240)
    } else {
        primary
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "argument group is the API boundary"
)]
pub(super) fn draw_panel(
    ui: &mut egui::Ui,
    dark: bool,
    backdrop: Option<crate::frost::Backdrop>,
    tiles: &[Tile],
    volume: u32,
    mute: bool,
    has_audio: bool,
    battery: Battery,
    toggles: &Toggles,
    // Cached brightness level; `bright_ready` is false without DDC/CI.
    bright: u32,
    bright_ready: bool,
    hover: Option<Hit>,
    icon_accent: Option<Color32>,
) -> (Vec<EguiRect>, EguiRect, EguiRect) {
    let rect = ui.max_rect();
    let painter = ui.painter().clone();

    // Shared panel style: base fill, overlay, hairline, three text tiers.
    let style = PanelStyle::current(dark, backdrop.is_some());
    style.paint_frame(&painter, rect);
    let (tc, sub) = (style.ink(), style.ink_sub());
    let accent = crate::widgets::style::accent().unwrap_or(ui.visuals().selection.bg_fill);
    // Icon theme color, behind its own `UiAccentCcIcons` toggle; off means a
    // neutral foreground.
    let icon_color = icon_accent.unwrap_or(tc);

    // Title
    painter.text(
        egui::pos2(rect.left() + PANEL_W * 0.5, rect.top() + PM + 14.0),
        Align2::CENTER_CENTER,
        nooksill_core::i18n::t("Control Center"),
        FontId::proportional(15.0),
        tc,
    );

    let (tx0, ty0) = tile_origin();
    let tw = tile_w();
    let mut hits = Vec::with_capacity(tiles.len());

    for (k, tile) in tiles.iter().enumerate() {
        let col = k % control::COLS;
        let row = k / control::COLS;
        let x = rect.left() + tx0 + col as f32 * (tw + TILE_GAP);
        let y = rect.top() + ty0 + row as f32 * (TILE_H + TILE_GAP);
        let r = EguiRect::from_min_size(egui::pos2(x, y), egui::vec2(tw, TILE_H));
        hits.push(r);

        let on = match tile {
            Tile::Wifi => toggles.wifi.as_ref().is_some_and(|w| w.on),
            Tile::Ethernet => true,
            Tile::Bluetooth => toggles.bt_on.unwrap_or(false),
            Tile::Location => toggles.location_on.unwrap_or(false),
            Tile::DarkMode => dark,
            Tile::Settings | Tile::Hotspot => false,
        };
        // A connected WiFi tile shows the SSID instead of the generic label.
        let label = match tile {
            Tile::Wifi => toggles
                .wifi
                .as_ref()
                .and_then(|w| w.ssid.as_deref())
                .unwrap_or_else(|| tile.label()),
            _ => tile.label(),
        };
        let hovered = hover == Some(Hit::Tile(k));
        if on {
            style.paint_glass_accent(&painter, r, f32::from(PanelStyle::R_CARD), backdrop, accent);
        } else {
            style.paint_glass(
                &painter,
                r,
                f32::from(PanelStyle::R_CARD),
                backdrop,
                hovered,
            );
        }

        // Off state uses the primary neutral ink; the accent is reserved for
        // the active fill and cannot be relied on for text contrast.
        let fg = tile_foreground(on, tc);
        let state = IconState {
            active: on,
            ..IconState::default()
        };
        crate::glyph::control_tile(
            &painter,
            EguiRect::from_center_size(egui::pos2(x + tw * 0.5, y + 24.0), egui::vec2(24.0, 24.0)),
            *tile,
            IconStyle::new(fg, accent, state),
        );
        // Truncate instead of painting: a long SSID would run over the
        // neighbouring tiles.
        crate::text::draw_truncated(
            &painter,
            egui::pos2(x + tw * 0.5, y + 52.0),
            Align2::CENTER_CENTER,
            label,
            tw - 8.0,
            11.5,
            tile_label_color(on, tc),
        );
    }

    // Volume slider.
    let rows = control::rows(tiles.len());
    let sy = rect.top() + ty0 + rows as f32 * (TILE_H + TILE_GAP) + 6.0;
    let slider = EguiRect::from_min_size(
        egui::pos2(rect.left() + tx0, sy),
        egui::vec2(
            tw * control::COLS as f32 + TILE_GAP * (control::COLS as f32 - 1.0),
            SLIDER_H,
        ),
    );
    let icon_c = egui::pos2(slider.left() + 11.0, slider.center().y);
    crate::glyph::speaker(
        &painter,
        EguiRect::from_center_size(icon_c, egui::vec2(20.0, 20.0)),
        IconStyle::new(
            icon_color,
            accent,
            IconState {
                level: volume as f32 / 100.0,
                muted: mute,
                ..IconState::default()
            },
        ),
    );
    let track_bg = if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 70)
    } else {
        Color32::from_rgba_unmultiplied(0, 0, 0, 40)
    };
    paint_track(
        &painter,
        slider,
        if has_audio {
            volume as f32 / 100.0
        } else {
            0.0
        },
        if has_audio { accent } else { sub },
        track_bg,
    );

    // The brightness row is always drawn. Without DDC/CI it is greyed out;
    // dragging still moves the cached knob and retries the hardware probe.
    let bright_slider = EguiRect::from_min_size(
        egui::pos2(rect.left() + tx0, sy + SLIDER_H + 8.0),
        egui::vec2(slider.width(), SLIDER_H),
    );
    let bright_fg = if bright_ready { icon_color } else { sub };
    crate::glyph::brightness(
        &painter,
        EguiRect::from_center_size(
            egui::pos2(bright_slider.left() + 11.0, bright_slider.center().y),
            egui::vec2(20.0, 20.0),
        ),
        IconStyle::new(
            bright_fg,
            accent,
            IconState {
                level: bright as f32 / 100.0,
                ..IconState::default()
            },
        ),
    );
    paint_track(
        &painter,
        bright_slider,
        bright as f32 / 100.0,
        if bright_ready { accent } else { sub },
        track_bg,
    );

    // Battery caption sits under the brightness slider.
    let last = bright_slider;
    painter.text(
        egui::pos2(last.left(), last.bottom() + 8.0),
        Align2::LEFT_TOP,
        battery.text(),
        FontId::proportional(11.0),
        sub,
    );

    (hits, slider, bright_slider)
}

/// Paints a slider track, its accent fill and the knob.
fn paint_track(
    painter: &egui::Painter,
    slider: EguiRect,
    frac: f32,
    fill: Color32,
    track_bg: Color32,
) {
    let track = EguiRect::from_min_max(
        egui::pos2(slider.left() + 30.0, slider.center().y - 3.0),
        egui::pos2(slider.right() - 4.0, slider.center().y + 3.0),
    );
    // A pill: half the short side, no near-square ends.
    painter.rect_filled(track, PanelStyle::pill(track.height()), track_bg);
    let filled_w = track.width() * frac.clamp(0.0, 1.0);
    if filled_w > 1.0 {
        painter.rect_filled(
            EguiRect::from_min_size(track.min, egui::vec2(filled_w, track.height())),
            PanelStyle::pill(track.height()),
            fill,
        );
    }
    // The knob stays inside the track even at both ends.
    let knob_x = (track.left() + filled_w).clamp(track.left() + 7.0, track.right() - 7.0);
    painter.circle_filled(
        egui::pos2(knob_x, slider.center().y),
        7.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, 255),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_tile_foreground_is_neutral_ink() {
        let ink = Color32::from_rgb(28, 28, 34);
        assert_eq!(tile_foreground(false, ink), ink);
        assert_eq!(tile_foreground(true, ink), Color32::WHITE);
        assert_eq!(tile_label_color(false, ink), ink);
        assert_eq!(
            tile_label_color(true, ink),
            Color32::from_rgba_unmultiplied(255, 255, 255, 240)
        );
    }
}
