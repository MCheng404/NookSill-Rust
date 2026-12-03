//! Config to style publication: accent, prefs, capture cadence and rim weight.

use super::*;

/// Resolve and publish the panel accent.
///
/// Memoized on the config value and the look epoch: this runs beside
/// `sync_prefs` every frame, and `accent::resolve` reaches DWM when following
/// the system, so resolving unconditionally would add a round-trip per frame.
pub fn sync_accent(cfg: &Config, look_epoch: u32) {
    let key = cfg.get_i32(Key::UI_ACCENT);
    if ACCENT_KEY.load(Ordering::Relaxed) == key
        && ACCENT_EPOCH.load(Ordering::Relaxed) == look_epoch
    {
        return;
    }
    let raw = crate::accent::resolve(cfg)
        .map(|[r, g, b]| color::to_colorref(color::argb(255, r, g, b)) as i32)
        .unwrap_or(-1);
    UI_ACCENT.store(raw, Ordering::Relaxed);
    ACCENT_KEY.store(key, Ordering::Relaxed);
    ACCENT_EPOCH.store(look_epoch, Ordering::Relaxed);
}

/// Refresh the panel prefs after a config load or edit.
pub fn sync_prefs(cfg: &Config) {
    crate::widgets::framework::prefs::sync_prefs(cfg);
    crate::frost::set_glow_strength(cfg.get_i32(Key::GLOW_STRENGTH));
    crate::gpu::set_gpu_accel(cfg.get_i32(Key::GPU_ACCEL) != 0);
    crate::frost::set_rim(rim_from_cfg(cfg));
    crate::frost::set_mode(crate::frost::Mode::from_code(cfg.get_i32(Key::FROST_MODE)));
    crate::frost::set_cadence(cadence_from_cfg(cfg));
    SEM_DANGER.store(cfg.get_i32(Key::UI_DANGER), Ordering::Relaxed);
    SEM_SUCCESS.store(cfg.get_i32(Key::UI_SUCCESS), Ordering::Relaxed);
    nooksill_platform::net::set_proxy(cfg.get_i32(Key::NET_PROXY), &cfg.proxy);
    PANEL_OPACITY.store(
        cfg.get_i32(Key::PANEL_OPACITY).clamp(0, 100) as u8,
        Ordering::Relaxed,
    );
    PANEL_OVERLAY.store(
        cfg.get_i32(Key::PANEL_OVERLAY).clamp(0, 100) as u8,
        Ordering::Relaxed,
    );
}

/// Resolve the capture cadence from the seven timing keys.
///
/// Only the capture modes read it, but it is published unconditionally: the
/// mode can change at runtime and the thread must not see a stale cadence.
pub(super) fn cadence_from_cfg(cfg: &Config) -> crate::frost::Cadence {
    use std::time::Duration;
    let ms = |key| Duration::from_millis(cfg.get_i32(key).max(0) as u64);
    crate::frost::Cadence {
        capture_pct: cfg.get_i32(Key::FROST_CAPTURE_PCT).clamp(10, 100) as u8,
        active: ms(Key::FROST_ACTIVE_MS),
        idle: ms(Key::FROST_IDLE_MS),
        idle_max: ms(Key::FROST_IDLE_MAX_MS),
        probe: ms(Key::FROST_PROBE_MS),
        min_gap: ms(Key::FROST_MIN_GAP_MS),
        force_gap: ms(Key::FROST_FORCE_MS),
    }
}

/// Resolve the glass edge weight: a preset, or the three custom keys.
///
/// Custom width and bend are whole points because the slider readout shows the
/// raw value; presets keep their fractional values.
fn rim_from_cfg(cfg: &Config) -> crate::frost::Rim {
    crate::frost::Rim::preset(cfg.get_i32(Key::RIM_STYLE)).unwrap_or(crate::frost::Rim {
        width: cfg.get_i32(Key::RIM_WIDTH) as f32,
        bend: cfg.get_i32(Key::RIM_BEND) as f32,
        gain: cfg.get_i32(Key::RIM_DARK) as f32 / 100.0,
    })
}
