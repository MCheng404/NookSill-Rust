//! Semantic colour tokens shared by every UI surface.
//!
//! Primitive RGB values live here once; windows map them to their own
//! component tokens (glass alpha, bar gradient, bubble fill). A component may
//! override a token for a real reason, but it must not invent a second ink or
//! danger colour: that is how the same label ends up three shades of grey.

/// Destructive actions and weekend dates, independent of the accent.
pub const DANGER: [u8; 3] = [230, 74, 70];
/// Running indicators.
pub const SUCCESS: [u8; 3] = [80, 200, 120];

/// The shared text and surface palette for one theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tokens {
    /// Opaque surface the UI paints on before glass tint and alpha.
    pub surface: [u8; 3],
    /// Primary text.
    pub ink: [u8; 3],
    /// Secondary text.
    pub ink_sub: [u8; 3],
    /// Captions and disabled text.
    pub faint: [u8; 3],
    /// Divider colour; `line_alpha` carries its strength.
    pub line: [u8; 3],
    pub line_alpha: u8,
    /// Hover wash strength over a card.
    pub hover_alpha: u8,
}

/// Semantic tokens for `dark` (true) or light (false).
#[must_use]
pub fn tokens(dark: bool) -> Tokens {
    if dark {
        Tokens {
            surface: [24, 25, 30],
            ink: [240, 240, 245],
            ink_sub: [222, 226, 236],
            faint: [200, 200, 210],
            line: [255, 255, 255],
            line_alpha: 38,
            hover_alpha: 30,
        }
    } else {
        Tokens {
            surface: [246, 247, 250],
            ink: [28, 28, 34],
            // Old PanelStyle mixed the grey toward the primary ink so the
            // tiers stayed apart on frosted glass; keep those ratios here.
            ink_sub: mix([28, 28, 34], [100, 104, 118], 0.20),
            faint: mix([28, 28, 34], [100, 104, 118], 0.72),
            line: [0, 0, 0],
            line_alpha: 30,
            hover_alpha: 20,
        }
    }
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let step = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    [step(a[0], b[0]), step(a[1], b[1]), step(a[2], b[2])]
}

/// WCAG relative luminance of an opaque sRGB triple.
#[must_use]
pub fn luminance(c: [u8; 3]) -> f32 {
    let linear = |v: u8| {
        let s = f32::from(v) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])
}

/// WCAG contrast ratio between two opaque colours.
#[must_use]
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_ink_clears_aaa_on_the_surface() {
        for dark in [false, true] {
            let t = tokens(dark);
            assert!(
                contrast(t.ink, t.surface) >= 7.0,
                "dark={dark} ratio {}",
                contrast(t.ink, t.surface)
            );
        }
    }

    #[test]
    fn secondary_ink_clears_aa_and_stays_below_the_primary() {
        for dark in [false, true] {
            let t = tokens(dark);
            let sub = contrast(t.ink_sub, t.surface);
            assert!(sub >= 4.5, "dark={dark} ratio {sub}");
            assert!(sub < contrast(t.ink, t.surface));
        }
    }

    #[test]
    fn text_tiers_keep_their_order() {
        for dark in [false, true] {
            let t = tokens(dark);
            // In dark mode every tier is lighter than the surface; in light
            // mode every tier is darker. Compare distances, not raw channels.
            let d = |c: [u8; 3]| contrast(c, t.surface);
            assert!(d(t.ink) > d(t.ink_sub));
            assert!(d(t.ink_sub) > d(t.faint));
        }
    }
}
