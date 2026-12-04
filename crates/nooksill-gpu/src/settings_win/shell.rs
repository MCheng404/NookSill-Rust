//! The settings shell UI and its frost variant.

use super::*;

/// The backdrop hook handed to `settings_ui`; named to keep the type readable.
type GlassFn = dyn Fn(&egui::Painter, egui::Rect, f32);

/// Draws the window shell: background, title bar and close button, leaving
/// the middle to `settings_ui`.
///
/// The shell lives here rather than in `pages.rs`: the kittest there walks
/// every widget, so one more button means several assertion updates, while
/// "does the settings window have a close button" is a window-level question
/// with the same answer for every page.
///
/// Public because the offscreen screenshot (`examples/settings_shot.rs`) must
/// draw the same shell; a look-alike would not represent the real window.
pub fn shell(ui: &mut egui::Ui, state: &mut SettingsState, cfg: &mut Config, out: &mut Outcome) {
    shell_with_frost(ui, state, cfg, out, None);
}

/// [`shell`] with the frosted-glass variant.
///
/// The offscreen screenshot uses the plain shell (there is no desktop to
/// capture), the real window uses this one; both share a single shell
/// implementation so the screenshot matches the real window.
pub fn shell_with_frost(
    ui: &mut egui::Ui,
    state: &mut SettingsState,
    cfg: &mut Config,
    out: &mut Outcome,
    backdrop: Option<crate::frost::Backdrop>,
) {
    let frost = backdrop.is_some();
    // A theme switch restores egui's default style; clear label selection
    // before the brand line, not only inside `settings_ui` below.
    nooksill_settings::disable_label_selection(ui.ctx());
    // The accent color must reach `Visuals` before any child `Ui` is built:
    // children inherit the style they were created with.
    crate::accent::apply_visuals(ui, cfg);
    let rect = ui.max_rect();
    let dark = ui.visuals().dark_mode;
    // 250/255 leaves the rounded edge slightly transparent so it melts into
    // the desktop without letting the wallpaper interfere with reading.
    // Frost mode drops to 140/255 so the blurred desktop shows through.
    let bg = if frost {
        crate::frost::panel_bg(dark, true)
    } else {
        let surface = nooksill_core::theme::tokens(dark).surface;
        Color32::from_rgba_unmultiplied(surface[0], surface[1], surface[2], 250)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(20), bg);
    // The frosted backdrop already carries a soft-light mesh, but the shell
    // wash sits on top of it and flattens the modelling. Repeat the operator
    // on the wash so the single layer reads as a graduated surface.
    nooksill_settings::glow::paint(
        ui,
        rect,
        20.0,
        state.glow,
        cfg.get_i32(nooksill_core::config::Key::GLOW_STRENGTH),
    );

    // A second wash over the window surface while a modal is up: the frosted
    // desktop underneath loses one more step of contrast, so the whole
    // settings window reads as out of focus behind the card.
    if state.modal.is_some() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(20),
            if dark {
                Color32::from_rgba_unmultiplied(14, 16, 22, 46)
            } else {
                Color32::from_rgba_unmultiplied(250, 251, 254, 54)
            },
        );
    }

    let inner = rect.shrink(nooksill_settings::SHELL_PAD);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
    );

    // Top bar: brand, centered search, status plus the close icon.
    //
    // All three are positioned with absolute rects: the search box has to be
    // geometrically centered and the brand has to be centered inside the nav
    // width, which flex and margins cannot do (they shift with the text
    // width).
    let bar_h = nooksill_settings::BAR_H;
    let bar = egui::Rect::from_min_size(
        child.max_rect().min,
        egui::vec2(child.max_rect().width(), bar_h),
    );
    let nav_w = nooksill_settings::NAV_W;

    // Ctrl+K focuses the search box.
    let ctrl_k = child
        .ctx()
        .input(|i| i.key_pressed(egui::Key::K) && i.modifiers.ctrl);
    // The fixed id is deliberate: Ctrl+K must request focus for the same
    // field across frames.
    let search_id = egui::Id::unique("nav-search");
    if ctrl_k {
        child.memory_mut(|m| m.request_focus(search_id));
    }

    // Brand: one nav-width slot, text centered in it to line up with the nav
    // items below.
    let mut brand = child.new_child(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(bar.min, egui::vec2(nav_w, bar_h)))
            .layout(Layout::top_down(Align::Center)),
    );
    // Inside a group the brand slot doubles as the group title: the sidebar
    // no longer repeats it, so this is the only place naming the column.
    let brand_text = state.sub.map_or("NookSill", |g| g.label());
    brand.centered_and_justified(|ui| {
        ui.label(RichText::new(brand_text).size(20.0).strong());
    });

    // Search: shares `nooksill_settings::text_field` with every other input.
    //
    // The shared widget draws the shell (rounded corners, fill, focus glow,
    // icon, shortcut, clear button); the text uses the official
    // `align(Align2::LEFT_CENTER)`. Squeezing a `TextEdit` into a 34 px high
    // zero-padding `Frame` left the text sitting at the top of its content
    // height, visibly too high.
    let search_rect = egui::Rect::from_center_size(
        bar.center(),
        egui::vec2(
            nooksill_settings::SEARCH_W,
            nooksill_settings::text_field::FIELD_H,
        ),
    );
    nooksill_settings::text_field::text_field(
        &mut child,
        search_rect,
        search_id,
        &mut state.nav_filter,
        &nooksill_settings::text_field::FieldOpts {
            hint: nooksill_core::i18n::t("Search settings…"),
            icon: nooksill_settings::text_field::FieldIcon::Search,
            trailing: Some("Ctrl K"),
            clearable: true,
            label: None,
        },
    );

    // Right column: status plus a self-drawn close icon in the accent color.
    // Right-to-left, so the first allocation ends up on the right: the icon
    // has to hug the window edge.
    let right = egui::Rect::from_min_max(
        egui::pos2(bar.left() + nav_w, bar.top()),
        egui::pos2(bar.right(), bar.bottom()),
    );
    let mut side = child.new_child(
        egui::UiBuilder::new()
            .max_rect(right)
            .layout(Layout::right_to_left(Align::Center)),
    );
    let (btn, resp) = side.allocate_exact_size(
        egui::vec2(nooksill_settings::CLOSE_BTN, nooksill_settings::CLOSE_BTN),
        egui::Sense::click(),
    );
    let (icon_color, hover_bg) = {
        let v = side.visuals();
        (
            v.selection.stroke.color,
            v.selection.bg_fill.linear_multiply(0.85),
        )
    };
    if resp.hovered() {
        side.painter()
            .rect_filled(btn, egui::CornerRadius::same(10), hover_bg);
    }
    let c = btn.center();
    let d = 5.0;
    let p = side.painter();
    diag_line(
        p,
        egui::pos2(c.x - d, c.y - d),
        egui::pos2(c.x + d, c.y + d),
        1.8,
        icon_color,
    );
    diag_line(
        p,
        egui::pos2(c.x + d, c.y - d),
        egui::pos2(c.x - d, c.y + d),
        1.8,
        icon_color,
    );
    // A self-drawn widget must report its node, otherwise screen readers and
    // kittest cannot find it.
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, nooksill_core::i18n::t("Close"))
    });
    if resp.clicked() {
        out.command = Some(Command::Close);
    }
    if !state.status.is_empty() {
        side.add_space(8.0);
        side.label(RichText::new(&state.status).small().weak());
    }

    // A child `Ui` does not advance the parent cursor: push the body start
    // below the top bar by hand.
    child.add_space(bar_h);

    // The card tint stays in `nooksill-settings`; only the backdrop slice comes
    // from here, because the capture and the curved-glass mesh live in this
    // crate and settings sits below it in the dependency graph.
    //
    // The shell wash is repeated over the slice on purpose: a card sampling the
    // raw backdrop has more contrast than the window around it, and at the
    // bright end of a wallpaper that washed out the weak row labels (measured
    // 103/255 behind 140/255 text). This delivers the window's own surface.
    let glass: Option<Box<GlassFn>> = backdrop.map(|bd| {
        let wash = crate::frost::panel_bg(dark, true);
        let f: Box<GlassFn> = Box::new(move |p, r, radius| {
            p.add(crate::frost::round::image(r, radius, bd.tex, bd.win));
            p.rect_filled(r, egui::CornerRadius::same(radius.round() as u8), wash);
        });
        f
    });
    let mut page_out = settings_ui(&mut child, cfg, state, glass.as_deref());
    out.changed |= page_out.changed;
    if out.command.is_none() {
        out.command = page_out.command.take();
    }
}

/// Antialiased diagonal stroke for the close glyph.
fn diag_line(p: &egui::Painter, a: egui::Pos2, b: egui::Pos2, width: f32, color: egui::Color32) {
    let d = b - a;
    let n = egui::vec2(-d.y, d.x).normalized() * (width * 0.5);
    p.add(egui::Shape::convex_polygon(
        vec![a + n, b + n, b - n, a - n],
        color,
        egui::Stroke::NONE,
    ));
}
