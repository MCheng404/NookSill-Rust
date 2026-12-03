//! Shared visual style for popup panels.
//! Every rectangle gets at least `R_SMALL` corners; pills use half their short side.

use egui::{Color32, CornerRadius, Painter, Rect, Stroke, StrokeKind};
use nooksill_core::color;
use nooksill_core::config::panel::{Backdrop, Prefs};
use nooksill_core::config::{Config, Key};
use nooksill_core::theme;
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU8, Ordering};

mod sync;

pub use sync::{sync_accent, sync_prefs};

/// Panel prefs, synced from config each frame.
///
/// Panel constructors only take `dark`, so config reaches them via these statics.
pub(super) static PANEL_OPACITY: AtomicU8 = AtomicU8::new(0);
pub(super) static PANEL_OVERLAY: AtomicU8 = AtomicU8::new(28);
/// Semantic colours as COLORREF, seeded with the shipped values so an offscreen
/// render that never calls `sync_prefs` still gets the intended palette.
pub(super) static SEM_DANGER: AtomicI32 = AtomicI32::new(4_606_694);
pub(super) static SEM_SUCCESS: AtomicI32 = AtomicI32::new(7_915_600);
/// Resolved UI accent as COLORREF; `-1` leaves egui's own selection colour.
pub(super) static UI_ACCENT: AtomicI32 = AtomicI32::new(-1);
/// What the published accent was resolved from: the config value and the look
/// epoch, so a system accent change is picked up without a per-frame resolve.
pub(super) static ACCENT_KEY: AtomicI32 = AtomicI32::new(i32::MIN);
pub(super) static ACCENT_EPOCH: AtomicU32 = AtomicU32::new(u32::MAX);

fn sem(raw: i32) -> Color32 {
    // Same packing as every other colour key, so the settings swatch and the
    // painted widget cannot disagree about which byte is red.
    let c = color::from_colorref(raw.max(0) as u32);
    Color32::from_rgb(color::red(c), color::green(c), color::blue(c))
}

/// Token triple to egui colour, used by every semantic accessor below.
fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Token triple plus a component alpha.
fn rgba(c: [u8; 3], a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a)
}

/// Mix two opaque colours through the shared `color::mix`, so the byte packing
/// matches every other colour in the app.
fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let pack = |c: Color32| color::argb(255, c.r(), c.g(), c.b());
    let m = color::mix(pack(a), pack(b), t);
    Color32::from_rgb(color::red(m), color::green(m), color::blue(m))
}

/// Weekend dates, solar terms and destructive actions.
///
/// Deliberately not derived from the accent: red has to keep meaning danger
/// whatever hue the user picked.
#[must_use]
pub fn danger() -> Color32 {
    sem(SEM_DANGER.load(Ordering::Relaxed))
}

/// The running indicator.
#[must_use]
pub fn success() -> Color32 {
    sem(SEM_SUCCESS.load(Ordering::Relaxed))
}

/// The theme colour popup panels paint with.
///
/// Panels hold no `Config`, and `accent::apply_visuals` runs only in the
/// settings window -- so `ui.visuals().selection.bg_fill` inside a panel is
/// egui's default blue, not the user's accent. Read this instead.
#[must_use]
pub fn accent() -> Option<Color32> {
    let raw = UI_ACCENT.load(Ordering::Relaxed);
    if raw < 0 {
        None
    } else {
        Some(sem(raw))
    }
}

/// Panel visual parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelStyle {
    pub dark: bool,
    /// Whether a frosted backdrop already exists behind the panel.
    ///
    /// Then the base fill becomes a translucent tint so the blur shows through.
    pub frosted: bool,
    /// Resolved background material; `FollowBar` never reaches this field.
    pub material: Backdrop,
    /// User opacity percent; `0` picks an automatic value from `frosted`.
    opacity: u8,
    /// Overlay strength, `0..100`.
    overlay: u8,
    /// Outer corner radius; the grid popup reads `GridRad`.
    pub radius: u8,
}

impl PanelStyle {
    /// Outer panel corner radius.
    pub const R_PANEL: u8 = 18;
    /// Sub-card corner radius.
    pub const R_CARD: u8 = 12;
    /// Input field and progress bar corner radius.
    pub const R_FIELD: u8 = 10;
    /// Smallest radius; no rectangle keeps a sharp corner.
    pub const R_SMALL: u8 = 8;
    /// Accent opacity over the glass for an active surface. Enough of the hue
    /// survives to read the state at a glance, while the tinted blur underneath
    /// still shows through.
    const ACCENT_MIX: u8 = 176;
    /// Light mode lays more of the accent down: egui blends in linear space, so
    /// a dark accent over a bright tint comes back lighter and less saturated
    /// than the same mix in gamma space, and darkening alone barely moves it.
    const ACCENT_MIX_LIGHT: u8 = 214;
    /// How much of the panel's own opacity the glass tint gives back to the
    /// backdrop. Dark mode's white ink tolerates the bleed; light mode's dark
    /// ink does not, and a sub-card is allowed to be thicker than the sheet it
    /// sits on -- otherwise the panel's own 78% caps the floor near mid-grey,
    /// where no text tier can clear 4.5:1 without collapsing into black.
    const TINT_DROP_DARK: u8 = 60;
    const TINT_LIFT_LIGHT: u8 = 26;
    /// Light-mode accent fill is mixed toward black so a white glyph on it keeps
    /// its contrast; the stroke stays the untouched accent so the hue still
    /// identifies the state.
    const ACCENT_DARKEN_LIGHT: f32 = 0.65;

    /// Builds from config (tests and offscreen renders). Production uses [`Self::current`].
    #[must_use]
    pub fn from_cfg(cfg: &Config, dark: bool, frosted: bool) -> Self {
        Self {
            dark,
            frosted,
            material: Prefs::from_cfg(cfg).material(cfg.bg_mode),
            opacity: cfg.get_i32(Key::PANEL_OPACITY).clamp(0, 100) as u8,
            overlay: cfg.get_i32(Key::PANEL_OVERLAY).clamp(0, 100) as u8,
            radius: Self::R_PANEL,
        }
    }

    /// Reads the current prefs. `frosted` comes from `FrameRenderer::frost_on()`.
    #[must_use]
    pub fn current(dark: bool, frosted: bool) -> Self {
        Self {
            dark,
            frosted,
            material: crate::widgets::framework::prefs::material(),
            opacity: PANEL_OPACITY.load(Ordering::Relaxed),
            overlay: PANEL_OVERLAY.load(Ordering::Relaxed),
            radius: Self::R_PANEL,
        }
    }

    /// Builds with the shipped defaults (offscreen previews).
    #[must_use]
    pub fn preview(dark: bool, frosted: bool) -> Self {
        Self {
            dark,
            frosted,
            material: Backdrop::Frost,
            opacity: 0,
            overlay: 28,
            radius: Self::R_PANEL,
        }
    }

    /// Overrides the panel opacity and corner radius (folder grid popup).
    #[must_use]
    pub fn with_glass(mut self, opacity: u8, radius: u8) -> Self {
        if opacity > 0 {
            self.opacity = opacity;
        }
        self.radius = radius;
        self
    }

    /// Whether a blurred backdrop sits behind the panel.
    ///
    /// Either a slice we captured ourselves, or the one DWM composites in the
    /// host backdrop mode -- there we hold no texture, and treating that as
    /// "no blur" would make the base fill opaque and cover the system's blur.
    fn blurred(&self) -> bool {
        self.frosted || crate::frost::mode() == crate::frost::Mode::HostBackdrop
    }

    /// Alpha of the panel base fill.
    ///
    /// Auto mode follows the frost: 78% when blurred so the texture shows
    /// through, 97% otherwise so text does not wash out over black.
    fn alpha(&self) -> u8 {
        let pct = if self.opacity > 0 {
            self.opacity as f32
        } else if self.blurred() && self.material == Backdrop::Frost {
            78.0
        } else {
            97.0
        };
        (pct / 100.0 * 255.0).round().clamp(0.0, 255.0) as u8
    }

    /// Panel base fill.
    #[must_use]
    pub fn bg(&self) -> Color32 {
        rgba(theme::tokens(self.dark).surface, self.alpha())
    }

    /// Hazy overlay painted on top of the frost.
    ///
    /// Keeps the background texture while lifting text contrast; also drawn
    /// without frost so the surface looks the same either way.
    #[must_use]
    pub fn overlay(&self) -> Color32 {
        let a = (self.overlay as f32 / 100.0 * 64.0).round() as u8;
        if self.dark {
            Color32::from_rgba_unmultiplied(12, 14, 20, a)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, a)
        }
    }

    /// Hairline border around the panel.
    #[must_use]
    pub fn border(&self) -> Color32 {
        let t = theme::tokens(self.dark);
        rgba(t.line, t.line_alpha)
    }

    /// Primary text color. Light mode must be dark.
    ///
    /// This uses RGBA order; `argbc(a,r,g,b)` takes alpha first.
    #[must_use]
    pub fn ink(&self) -> Color32 {
        rgb(theme::tokens(self.dark).ink)
    }

    /// Secondary text; dark mode needs a bright floor over frosted glass.
    #[must_use]
    pub fn ink_sub(&self) -> Color32 {
        rgb(theme::tokens(self.dark).ink_sub)
    }

    /// Faintest text, e.g. captions beside a divider.
    #[must_use]
    pub fn faint(&self) -> Color32 {
        rgb(theme::tokens(self.dark).faint)
    }

    /// Divider line color.
    #[must_use]
    pub fn line(&self) -> Color32 {
        let t = theme::tokens(self.dark);
        rgba(t.line, t.line_alpha + 8)
    }

    /// Opaque fill behind a focused text field.
    ///
    /// A neutral surface, not a semantic colour: it has to hide whatever is
    /// behind the caret so the text stays readable while typing.
    #[must_use]
    pub fn field_focus(&self) -> Color32 {
        if self.dark {
            Color32::from_rgb(38, 39, 47)
        } else {
            Color32::WHITE
        }
    }

    /// Sub-card fill, one step lighter than the panel base.
    #[must_use]
    pub fn card(&self) -> Color32 {
        let extra = (self.overlay as f32 / 100.0 * 20.0).round() as u8;
        let t = theme::tokens(self.dark);
        let base = if self.dark {
            t.hover_alpha
        } else {
            t.hover_alpha.saturating_sub(6)
        };
        rgba(
            t.line,
            base.saturating_add(if self.dark { extra } else { extra / 2 }),
        )
    }

    /// Sub-card fill while hovered.
    #[must_use]
    pub fn card_hover(&self) -> Color32 {
        let t = theme::tokens(self.dark);
        let a = if self.dark {
            t.hover_alpha * 2 - 2
        } else {
            t.hover_alpha + 8
        };
        rgba(t.line, a)
    }

    /// Pill radius: half the short side, capped at 255 (`CornerRadius` is `u8`).
    #[must_use]
    pub fn pill(h: f32) -> CornerRadius {
        CornerRadius::same((h * 0.5).round().clamp(2.0, 255.0) as u8)
    }

    /// Paints the panel frame: base fill, overlay, then the hairline border.
    pub fn paint_frame(&self, painter: &Painter, rect: Rect) {
        let radius = CornerRadius::same(self.radius);
        self.paint_base(painter, rect);
        painter.rect_filled(rect, radius, self.overlay());
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, self.border()),
            StrokeKind::Middle,
        );
        // Curved-glass rim: a thin shadow band plus a hairline lit line. Both
        // grow inward so the panel outline and hit geometry stay unchanged.
        // The weight follows the shared rim setting, so the panels and the
        // frost sheet never drift apart.
        let edge = crate::frost::rim().panel();
        let band = edge.band;
        let shadow = if self.dark {
            Color32::from_rgba_unmultiplied(0, 0, 0, edge.shadow_dark)
        } else {
            Color32::from_rgba_unmultiplied(0, 0, 0, edge.shadow_light)
        };
        let lit = if self.dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, edge.lit_dark)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, edge.lit_light)
        };
        painter.rect_stroke(
            rect.shrink(1.0),
            CornerRadius::same(Self::R_PANEL.saturating_sub(1)),
            Stroke::new(band, shadow),
            StrokeKind::Inside,
        );
        painter.rect_stroke(
            rect.shrink(band),
            CornerRadius::same(Self::R_PANEL.saturating_sub(band.round() as u8)),
            Stroke::new(1.0, lit),
            StrokeKind::Inside,
        );
    }

    /// Base fill for every material.
    ///
    /// Three panels draw their own overlay and border; they must still call
    /// this so a material switch is not silently ignored there.
    pub fn paint_base(&self, painter: &Painter, rect: Rect) {
        let radius = CornerRadius::same(self.radius);
        if self.material != Backdrop::Gradient {
            painter.rect_filled(rect, radius, self.bg());
            return;
        }
        // Flat two-colour fill; the outer corners stay rounded on the end bands.
        const STEPS: i32 = 16;
        let h = rect.height();
        if h <= 0.0 {
            painter.rect_filled(rect, radius, self.bg());
            return;
        }
        let (top, bottom) = if self.dark {
            ((24_u8, 25_u8, 30_u8), (40_u8, 43_u8, 52_u8))
        } else {
            ((246_u8, 247_u8, 250_u8), (224_u8, 228_u8, 238_u8))
        };
        let a = self.bg().a();
        for i in 0..STEPS {
            let t = (f64::from(i) + 0.5) / f64::from(STEPS);
            let mix = |lo: u8, hi: u8| {
                (f64::from(lo) + (f64::from(hi) - f64::from(lo)) * t)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            let fill = Color32::from_rgba_unmultiplied(
                mix(top.0, bottom.0),
                mix(top.1, bottom.1),
                mix(top.2, bottom.2),
                a,
            );
            let y0 = rect.top() + h * i as f32 / STEPS as f32;
            let y1 = rect.top() + h * (i + 1) as f32 / STEPS as f32;
            let band =
                Rect::from_min_max(egui::pos2(rect.left(), y0), egui::pos2(rect.right(), y1));
            let corners = CornerRadius {
                nw: if i == 0 { radius.nw } else { 0 },
                ne: if i == 0 { radius.ne } else { 0 },
                se: if i == STEPS - 1 { radius.se } else { 0 },
                sw: if i == STEPS - 1 { radius.sw } else { 0 },
            };
            painter.rect_filled(band, corners, fill);
        }
    }

    /// Paints a pill-shaped element (button, tag, switch border).
    pub fn paint_pill(&self, painter: &Painter, rect: Rect, fill: Color32) {
        painter.rect_filled(rect, Self::pill(rect.height()), fill);
    }

    /// Paints a sub-card as a frosted glass surface.
    ///
    /// `backdrop` is the panel window's own capture. Sampling it at `rect` makes
    /// the tile show the blur that sits behind *it*, not a flat grey block, and
    /// `frost::round::image` gives it the same curved rim as the panel.
    ///
    /// `None` (no capture, or a non-frost material) falls back to the plain card
    /// fill, so switching the material never leaves a stale glass tile behind.
    pub fn paint_glass(
        &self,
        painter: &Painter,
        rect: Rect,
        radius: f32,
        backdrop: Option<crate::frost::Backdrop>,
        hovered: bool,
    ) {
        let corners = CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8);
        if self.material == Backdrop::Frost {
            if let Some(bd) = backdrop {
                painter.add(crate::frost::round::image(rect, radius, bd.tex, bd.win));
                painter.rect_filled(rect, corners, self.glass_tint());
            }
        }
        painter.rect_filled(
            rect,
            corners,
            if hovered {
                self.card_hover()
            } else {
                self.card()
            },
        );
    }

    /// Accent-bearing surface on the glass sheet: an enabled tile, a selected
    /// segment, the primary action.
    ///
    /// ADR-123 kept these solid accent to protect the on/off contrast. That
    /// made every active surface an opaque block punched out of an otherwise
    /// continuous sheet. Here the accent is mixed over the same glass instead,
    /// and the contrast is protected by the tint underneath rather than by
    /// full opacity: the tint lays a dark floor, so a white glyph stays legible
    /// even over a bright desktop.
    ///
    /// Without a blurred backdrop there is nothing to mix into, so the solid
    /// accent fill is kept -- that is also the capture-failure fallback.
    pub fn paint_glass_accent(
        &self,
        painter: &Painter,
        rect: Rect,
        radius: f32,
        backdrop: Option<crate::frost::Backdrop>,
        accent: Color32,
    ) {
        let corners = CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8);
        if self.material != Backdrop::Frost || !self.blurred() {
            painter.rect_filled(rect, corners, accent);
            return;
        }
        if let Some(bd) = backdrop {
            painter.add(crate::frost::round::image(rect, radius, bd.tex, bd.win));
        }
        painter.rect_filled(rect, corners, self.glass_tint());
        // A white glyph sits on this fill. In light mode the tint is bright, so
        // the accent is mixed toward black first; the stroke below keeps the
        // untouched hue so the state stays identifiable.
        let fill = if self.dark {
            accent
        } else {
            blend(accent, Color32::BLACK, Self::ACCENT_DARKEN_LIGHT)
        };
        let mix = if self.dark {
            Self::ACCENT_MIX
        } else {
            Self::ACCENT_MIX_LIGHT
        };
        painter.rect_filled(
            rect,
            corners,
            Color32::from_rgba_unmultiplied(fill.r(), fill.g(), fill.b(), mix),
        );
        // The mix halves the hue gap to an inactive surface (measured RGB
        // distance 54.9 -> 28.9), and luma was never the cue. A crisp accent
        // edge carries the state instead, so the fill can stay glass.
        painter.rect_stroke(
            rect,
            corners,
            Stroke::new(1.4, accent),
            egui::StrokeKind::Inside,
        );
    }

    /// Tint laid over the frost slice inside a sub-card.
    ///
    /// A tile sits 60/255 lighter than its panel, so it reads as a raised glass
    /// surface instead of a hole punched through the tint. A panel the user
    /// forced fully opaque keeps its tiles opaque too.
    fn glass_tint(&self) -> Color32 {
        let panel = self.alpha();
        let a = if panel == 255 {
            255
        } else if self.dark {
            panel.saturating_sub(Self::TINT_DROP_DARK)
        } else {
            panel.saturating_add(Self::TINT_LIFT_LIGHT)
        };
        rgba(theme::tokens(self.dark).surface, a)
    }
}

impl Default for PanelStyle {
    fn default() -> Self {
        Self::preview(true, false)
    }
}

#[cfg(test)]
mod tests {
    use super::sync::cadence_from_cfg;
    use super::*;

    /// The runtime default and the config default are written in two places;
    /// if they drift, a fresh install captures at a cadence nobody chose.
    #[test]
    fn a_default_config_publishes_the_shipped_cadence() {
        let cfg = Config::default();
        assert_eq!(cadence_from_cfg(&cfg), crate::frost::Cadence::default());
    }

    /// Panels hold no Config and `apply_visuals` never runs in them, so the
    /// published accent is their only source of the theme colour. Two different
    /// picks must publish two different colours, and a pick must override the
    /// system accent rather than be ignored.
    #[test]
    fn panels_paint_with_the_published_theme_colour() {
        let _serial = crate::frost::mode_test_guard();
        let mut cfg = Config::default();
        cfg.apply_i32(
            Key::UI_ACCENT,
            color::to_colorref(color::argb(255, 200, 60, 40)) as i32,
        );
        sync_accent(&cfg, 1);
        assert_eq!(accent(), Some(Color32::from_rgb(200, 60, 40)));

        cfg.apply_i32(
            Key::UI_ACCENT,
            color::to_colorref(color::argb(255, 40, 160, 90)) as i32,
        );
        sync_accent(&cfg, 1);
        assert_eq!(
            accent(),
            Some(Color32::from_rgb(40, 160, 90)),
            "a new pick must republish even at the same look epoch"
        );
    }

    /// The light-mode readability fix has three parts that must stay together:
    /// a sub-card thicker than the sheet, secondary inks mixed toward the
    /// primary, and the text hierarchy still intact afterwards. Measured effect
    /// and the backdrop sweep live in `examples/glass_read.rs` and ADR-140.
    #[test]
    fn light_glass_lifts_the_floor_and_darkens_the_secondary_inks() {
        let light = PanelStyle::preview(false, true);
        let dark = PanelStyle::preview(true, true);
        assert!(
            light.glass_tint().a() > light.bg().a(),
            "light sub-card must be thicker than the sheet, or dark ink lands on mid-grey"
        );
        assert!(
            dark.glass_tint().a() < dark.bg().a(),
            "dark mode keeps its thinner, more transparent card"
        );
        let t = theme::tokens(false);
        assert_eq!(
            light.ink_sub().r(),
            t.ink_sub[0],
            "accessor must use the shared token"
        );
        assert_eq!(light.faint().r(), t.faint[0]);
        assert!(
            light.ink().r() < light.ink_sub().r(),
            "primary stays darkest"
        );
        assert!(
            light.ink_sub().r() < light.faint().r(),
            "secondary must stay darker than faint, or the tiers collapse"
        );
    }

    #[test]
    fn semantic_colours_come_from_config_not_from_the_accent() {
        // sync_prefs also publishes the frost mode, which other tests read.
        let _serial = crate::frost::mode_test_guard();
        let mut cfg = Config::default();
        sync_prefs(&cfg);
        assert_eq!(danger(), Color32::from_rgb(230, 74, 70));
        assert_eq!(success(), Color32::from_rgb(80, 200, 120));

        // A blue accent must not drag the danger colour along with it. Store the
        // edit exactly the way the settings picker does, so a byte-order drift
        // between the swatch and the painted widget fails here.
        cfg.apply_i32(Key::UI_ACCENT, 0x0000_78D4);
        let picked = color::to_colorref(color::argb(255, 255, 136, 0));
        cfg.apply_i32(Key::UI_DANGER, picked as i32);
        sync_prefs(&cfg);
        assert_eq!(danger(), Color32::from_rgb(255, 136, 0));
        assert_eq!(
            success(),
            Color32::from_rgb(80, 200, 120),
            "未改的键保持原值"
        );

        sync_prefs(&Config::default());
    }

    #[test]
    fn ink_is_opaque_and_contrasts_with_its_theme() {
        let light = PanelStyle::preview(false, false);
        let [r, g, b, a] = light.ink().to_srgba_unmultiplied();
        assert_eq!(a, 255);
        assert!(r < 80 && g < 80 && b < 80, "浅色模式主文字必须深色");

        let dark = PanelStyle::preview(true, false);
        let [r, g, b, a] = dark.ink().to_srgba_unmultiplied();
        assert_eq!(a, 255);
        assert!(r > 200 && g > 200 && b > 200, "深色模式主文字必须亮色");

        for s in [&light, &dark] {
            for c in [s.ink_sub(), s.faint()] {
                assert_eq!(c.a(), 255, "文字不该半透明");
            }
        }
    }

    #[test]
    fn frost_softens_the_base_but_user_opacity_wins() {
        let _serial = crate::frost::mode_test_guard();
        let solid = PanelStyle::preview(true, false);
        let frosted = PanelStyle::preview(true, true);
        assert!(frosted.bg().a() < solid.bg().a(), "有磨砂时底色应更透");

        let mut custom = PanelStyle::preview(true, false);
        custom.opacity = 40;
        assert_eq!(custom.bg().a(), 102, "用户值必须覆盖自动值");
        assert!(custom.bg().a() < solid.bg().a());
    }

    #[test]
    fn solid_stays_opaque_when_a_stale_backdrop_is_present() {
        let _serial = crate::frost::mode_test_guard();
        let mut s = PanelStyle::preview(true, true);
        s.material = Backdrop::Solid;
        assert_eq!(s.bg().a(), PanelStyle::preview(true, false).bg().a());
    }

    /// DWM composites the blur in this mode, so we hold no texture. Reading that
    /// as "no blur" would make the base fill opaque and hide the system's work.
    #[test]
    fn the_system_backdrop_keeps_the_base_translucent_without_a_texture() {
        let _serial = crate::frost::mode_test_guard();
        crate::frost::set_mode(crate::frost::Mode::HostBackdrop);
        let no_texture = PanelStyle::preview(true, false);
        assert_eq!(
            no_texture.bg().a(),
            PanelStyle::preview(true, true).bg().a(),
            "系统供模糊时底色应与手持纹理一样透"
        );
        // An explicit solid material still wins: the user asked for no blur.
        let mut solid = PanelStyle::preview(true, false);
        solid.material = Backdrop::Solid;
        assert_eq!(solid.bg().a(), 247, "实心材质不受模式影响");
        crate::frost::set_mode(crate::frost::Mode::Capture);
    }

    #[test]
    fn material_resolves_follow_bar_from_config() {
        let mut cfg = Config::default();
        assert_eq!(
            PanelStyle::from_cfg(&cfg, true, false).material,
            Backdrop::Frost
        );
        cfg.apply_i32(Key::BgMode, 0);
        assert_eq!(
            PanelStyle::from_cfg(&cfg, true, false).material,
            Backdrop::Solid
        );
        cfg.apply_i32(Key::BgMode, 1);
        assert_eq!(
            PanelStyle::from_cfg(&cfg, true, false).material,
            Backdrop::Gradient
        );
        cfg.apply_i32(Key::PANEL_BG, 1);
        assert_eq!(
            PanelStyle::from_cfg(&cfg, true, false).material,
            Backdrop::Gradient,
            "PanelBg is a legacy key; the bar material decides"
        );
    }

    /// A glass tile must let more of the blur through than its panel, or the
    /// sampled slice is invisible and the extra mesh is pure cost.
    #[test]
    fn a_glass_tile_is_lighter_than_its_panel() {
        let s = PanelStyle::preview(true, true);
        assert!(
            s.glass_tint().a() < s.bg().a(),
            "tile tint {} is not lighter than panel {}",
            s.glass_tint().a(),
            s.bg().a()
        );
    }

    /// Dragging panel opacity to 100 means "no see-through"; the tiles must
    /// follow instead of staying translucent on their own.
    #[test]
    fn a_fully_opaque_panel_keeps_its_tiles_opaque() {
        let mut s = PanelStyle::preview(true, true);
        s.opacity = 100;
        assert_eq!(s.bg().a(), 255);
        assert_eq!(s.glass_tint().a(), 255);
    }

    #[test]
    fn every_radius_is_rounded_and_pill_is_half_height() {
        const {
            assert!(PanelStyle::R_PANEL > 0);
            assert!(PanelStyle::R_CARD > 0);
            assert!(PanelStyle::R_FIELD > 0);
            assert!(PanelStyle::R_SMALL > 0);
        }
        assert_eq!(PanelStyle::pill(30.0).nw, 15);
        assert_eq!(PanelStyle::pill(1000.0).nw, 255, "上限要夹住 u8");
    }
}
