//! Glass edge weight, shared by the frost rim and the panel frame.
//!
//! One setting drives both: the presets supply the three rim numbers, and the
//! panel's shadow band and lit line interpolate between the light and thick
//! anchors on the dark-gain axis. Tuning the rim therefore never leaves the
//! panels looking like a different material.
//!
//! Stored as scaled integers rather than float atomics: tenths of a point and
//! whole percent are exactly the granularity the config keys expose.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// The three numbers that define the curved glass rim.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rim {
    /// Band width in logical points.
    pub width: f32,
    /// Outward UV bend at the boundary, in logical points.
    pub bend: f32,
    /// Dark-side gain, 0.0 ..= 0.6.
    pub gain: f32,
}

/// Panel frame edge derived from a [`Rim`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelEdge {
    /// Shadow band width in logical points.
    pub band: f32,
    pub shadow_dark: u8,
    pub shadow_light: u8,
    pub lit_dark: u8,
    pub lit_light: u8,
}

impl Rim {
    /// Thin sheet; the look ADR-121 settled on.
    pub const LIGHT: Rim = Rim {
        width: 4.0,
        bend: 6.0,
        gain: 0.16,
    };
    /// Default: halfway between light and the original thick glass.
    pub const STANDARD: Rim = Rim {
        width: 6.5,
        bend: 9.5,
        gain: 0.24,
    };
    /// The ADR-104 original, kept as a selectable preset.
    pub const THICK: Rim = Rim {
        width: 9.0,
        bend: 13.0,
        gain: 0.32,
    };

    /// Preset for a `RimStyle` value; `None` means custom, so the caller must
    /// read the three custom keys instead.
    #[must_use]
    pub fn preset(style: i32) -> Option<Rim> {
        match style {
            0 => Some(Self::LIGHT),
            2 => Some(Self::THICK),
            3 => None,
            _ => Some(Self::STANDARD),
        }
    }

    /// The panel edge that matches this weight.
    ///
    /// Endpoints are the shipped light and thick looks, so selecting either
    /// preset reproduces them exactly instead of approximating.
    #[must_use]
    pub fn panel(&self) -> PanelEdge {
        let span = Self::THICK.gain - Self::LIGHT.gain;
        let t = ((self.gain - Self::LIGHT.gain) / span).clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        PanelEdge {
            band: mix(1.5, 3.0),
            shadow_dark: mix(38.0, 70.0).round() as u8,
            shadow_light: mix(26.0, 45.0).round() as u8,
            lit_dark: mix(50.0, 72.0).round() as u8,
            lit_light: mix(64.0, 90.0).round() as u8,
        }
    }
}

static WIDTH_T: AtomicU32 = AtomicU32::new(65);
static BEND_T: AtomicU32 = AtomicU32::new(95);
static DARK_P: AtomicU32 = AtomicU32::new(24);

/// Publish a weight for the painters. Called from `sync_prefs`, so a change
/// applies on the next frame without a restart.
pub fn set_rim(r: Rim) {
    WIDTH_T.store((r.width * 10.0).round().clamp(0.0, 400.0) as u32, Relaxed);
    BEND_T.store((r.bend * 10.0).round().clamp(0.0, 400.0) as u32, Relaxed);
    DARK_P.store((r.gain * 100.0).round().clamp(0.0, 60.0) as u32, Relaxed);
}

/// The weight currently in effect.
#[must_use]
pub fn rim() -> Rim {
    Rim {
        width: WIDTH_T.load(Relaxed) as f32 / 10.0,
        bend: BEND_T.load(Relaxed) as f32 / 10.0,
        gain: DARK_P.load(Relaxed) as f32 / 100.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two anchors must reproduce the shipped looks exactly, otherwise
    /// picking a preset would silently change the panel edge.
    #[test]
    fn the_anchors_reproduce_the_shipped_panel_edges() {
        let light = Rim::LIGHT.panel();
        assert_eq!(light.band, 1.5);
        assert_eq!(
            (
                light.shadow_dark,
                light.shadow_light,
                light.lit_dark,
                light.lit_light
            ),
            (38, 26, 50, 64)
        );
        let thick = Rim::THICK.panel();
        assert_eq!(thick.band, 3.0);
        assert_eq!(
            (
                thick.shadow_dark,
                thick.shadow_light,
                thick.lit_dark,
                thick.lit_light
            ),
            (70, 45, 72, 90)
        );
    }

    /// A heavier rim must never make the panel edge lighter.
    #[test]
    fn the_panel_edge_monotonically_follows_the_weight() {
        let a = Rim::LIGHT.panel();
        let b = Rim::STANDARD.panel();
        let c = Rim::THICK.panel();
        assert!(a.band < b.band && b.band < c.band);
        assert!(a.shadow_dark < b.shadow_dark && b.shadow_dark < c.shadow_dark);
        assert!(a.lit_dark < b.lit_dark && b.lit_dark < c.lit_dark);
    }

    /// Out-of-range gains clamp instead of extrapolating past the anchors.
    #[test]
    fn an_extreme_gain_clamps_to_the_anchor() {
        let zero = Rim {
            gain: 0.0,
            ..Rim::LIGHT
        };
        assert_eq!(zero.panel(), Rim::LIGHT.panel());
        let huge = Rim {
            gain: 0.6,
            ..Rim::LIGHT
        };
        assert_eq!(huge.panel(), Rim::THICK.panel());
    }

    #[test]
    fn custom_style_has_no_preset() {
        assert_eq!(Rim::preset(3), None);
        assert_eq!(Rim::preset(0), Some(Rim::LIGHT));
        assert_eq!(Rim::preset(2), Some(Rim::THICK));
        // Unknown values fall back to the default rather than to custom.
        assert_eq!(Rim::preset(1), Some(Rim::STANDARD));
        assert_eq!(Rim::preset(99), Some(Rim::STANDARD));
    }

    /// The atomics round-trip at the config's own granularity.
    #[test]
    fn set_and_read_round_trip_at_config_granularity() {
        let want = Rim {
            width: 7.3,
            bend: 11.2,
            gain: 0.29,
        };
        set_rim(want);
        assert_eq!(rim(), want);
        set_rim(Rim::STANDARD);
        assert_eq!(rim(), Rim::STANDARD);
    }
}
