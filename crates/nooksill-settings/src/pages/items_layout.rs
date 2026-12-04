//! Shared visuals for the Dock items list and grid views.

use egui::{
    Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Response, RichText, Sense, Stroke,
    Ui, Vec2, WidgetInfo,
};

use super::view::LibIcon;

/// Grip label; also the AccessKit name used by tests and screen readers.
pub(super) const GRIP: &str = "⋮⋮";
/// Width of the drag grip column.
pub(super) const GRIP_W: f32 = 20.0;

/// One drag grip. Keep it separate from the row's other hit areas so a click
/// on the name still edits instead of starting a reorder.
pub(super) fn drag_handle(ui: &mut Ui, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(GRIP_W, 22.0), Sense::drag());
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, GRIP));
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(6), ui.visuals().faint_bg_color);
    let dot = ui.visuals().weak_text_color();
    for dy in [-5.0, 0.0, 5.0] {
        p.circle_filled(rect.center() + Vec2::new(0.0, dy), 1.5, dot);
    }
    resp.on_hover_text(tip)
}

/// Nearest cell to the pointer while dragging. Works for both the vertical
/// list and the wrapped grid because it compares cell centres in 2D.
pub(super) fn drag_target(rects: &[Rect], pos: Pos2) -> usize {
    let mut best = 0;
    let mut best_d = f32::INFINITY;
    for (i, rect) in rects.iter().enumerate() {
        let c = rect.center();
        let d = (pos.x - c.x).powi(2) + (pos.y - c.y).powi(2);
        if d < best_d {
            best_d = d;
            best = i;
        }
    }
    best
}

/// Icon of one item: decoded thumbnail when the host supplied one, otherwise
/// a deterministic colour tile with the leading character.
pub(super) fn icon_tile(ui: &mut Ui, rect: Rect, name: &str, icon: Option<&LibIcon>) {
    let size = rect.width().min(rect.height());
    let p = ui.painter();
    if let Some(tex) = icon.and_then(|row| row.tex.as_ref()) {
        p.image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        return;
    }
    let hue = name
        .bytes()
        .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32))
        % 360;
    let c = nooksill_core::color::hsv_to_rgb(hue as f32, 0.42, 0.78);
    p.rect_filled(
        rect,
        CornerRadius::same((size * 0.22).round() as u8),
        Color32::from_rgb(c.0, c.1, c.2),
    );
    let glyph: String = name.chars().take(1).collect();
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(size * 0.42),
        Color32::from_rgb(255, 255, 255),
    );
}

/// List view: a real horizontal rule with the label sitting on it, reading
/// as a structural divider instead of an abstract dashed swatch.
pub(super) fn separator_line(ui: &mut Ui, rect: Rect, label: &str) {
    // A one-pixel stroke on a fractional coordinate lands between physical
    // pixels and shows a jagged edge. Snap to the output grid, then fill a
    // thin rect: `rect_filled` is antialiased, `line_segment` is not.
    let ppp = ui.ctx().pixels_per_point();
    let y = (rect.center().y * ppp).round() / ppp;
    let half = 0.5 / ppp;
    let p = ui.painter();
    let sx = |v: f32| (v * ppp).round() / ppp;
    let chip_x0 = sx(rect.left() + 6.0);
    let chip_x1 = sx(chip_x0 + 64.0);
    let line_color = ui.visuals().weak_text_color();
    // Left stub, then the droplet tail that narrows into the rule. The chip
    // is painted last so the join stays hidden.
    p.rect_filled(
        Rect::from_min_max(
            Pos2::new(sx(rect.left() + 4.0), y - half),
            Pos2::new(chip_x0, y + half),
        ),
        CornerRadius::same(0),
        line_color,
    );
    let chip = Rect::from_min_max(Pos2::new(chip_x0, y - 10.0), Pos2::new(chip_x1, y + 10.0));
    let chip_fill = if ui.visuals().dark_mode {
        Color32::from_gray(56)
    } else {
        Color32::from_rgb(224, 229, 238)
    };
    // The chip's rounded right edge is the drop head. Shape and colour use
    // the same run: the taper reaches the rule early, while the gradient
    // keeps easing to the far end. A triangle strip carries per-vertex colour
    // and a transparent top/bottom fringe, so both the silhouette and the
    // gradient interpolate instead of stepping once per sample.
    let start_x = chip_x1 - 2.0;
    let end_x = sx(rect.right() - 4.0);
    let total = (end_x - start_x).max(1.0 / ppp);
    let steps = ((total * ppp * 8.0).ceil() as usize).max(1);
    let mut mesh = egui::Mesh::default();
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = sx(start_x + total * t);
        let h = raindrop_half_height(t, 0.42);
        let eased = t * t * (3.0 - 2.0 * t);
        let color = mix_color(chip_fill, line_color, eased);
        mesh.vertices.push(egui::epaint::Vertex::untextured(
            Pos2::new(x, y - h - 1.5),
            Color32::TRANSPARENT,
        ));
        mesh.vertices
            .push(egui::epaint::Vertex::untextured(Pos2::new(x, y - h), color));
        mesh.vertices
            .push(egui::epaint::Vertex::untextured(Pos2::new(x, y + h), color));
        mesh.vertices.push(egui::epaint::Vertex::untextured(
            Pos2::new(x, y + h + 1.5),
            Color32::TRANSPARENT,
        ));
    }
    for i in 0..steps {
        let a = (i * 4) as u32;
        let b = a + 4;
        for k in 0..3 {
            mesh.indices.extend_from_slice(&[a + k, b + k, b + k + 1]);
            mesh.indices
                .extend_from_slice(&[a + k, b + k + 1, a + k + 1]);
        }
    }
    p.add(egui::Shape::mesh(mesh));
    p.rect_filled(
        Rect::from_min_max(
            Pos2::new(sx(end_x - 2.0), y - half),
            Pos2::new(end_x, y + half),
        ),
        CornerRadius::same(0),
        line_color,
    );
    p.rect_filled(chip, CornerRadius::same(6), chip_fill);
    let mut chip_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(chip)
            .layout(Layout::top_down(egui::Align::Center)),
    );
    chip_ui.centered_and_justified(|ui| {
        ui.label(RichText::new(label).size(11.5).weak());
    });
}

/// Shallow quadratic taper, finished at `taper_end` of the whole gradient run.
fn raindrop_half_height(t: f32, taper_end: f32) -> f32 {
    let u = (t / taper_end).min(1.0);
    1.0 + 6.0 * (1.0 - u).powi(2)
}

/// Linear blend of two opaque colours, used by the tail segments.
fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| (x as f32 * (1.0 - t) + y as f32 * t).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

/// Grid view: the two neighbours sit at the cell edges and the divider owns
/// the clear slot between them. A missing neighbour becomes a dashed square.
pub(super) fn separator_gap(
    ui: &mut Ui,
    rect: Rect,
    left: Option<(&str, Option<&LibIcon>)>,
    right: Option<(&str, Option<&LibIcon>)>,
) {
    let c = rect.center();
    let side = rect.height().min(26.0);
    let pad = 12.0;
    let left_rect = Rect::from_center_size(
        Pos2::new(rect.left() + pad + side * 0.5, c.y),
        Vec2::splat(side),
    );
    let right_rect = Rect::from_center_size(
        Pos2::new(rect.right() - pad - side * 0.5, c.y),
        Vec2::splat(side),
    );

    // Draw the slot first, then the line, then the icons: nothing can cover
    // the divider and the gap on both sides stays visible.
    let p = ui.painter();
    let slot = Rect::from_center_size(c, Vec2::new(16.0, side + 6.0));
    p.rect_filled(slot, CornerRadius::same(8), ui.visuals().faint_bg_color);
    p.rect_filled(
        Rect::from_center_size(c, Vec2::new(2.0, side)),
        CornerRadius::same(1),
        ui.visuals().weak_text_color(),
    );

    match left {
        Some((name, icon)) => icon_tile(ui, left_rect, name, icon),
        None => dashed_placeholder(ui, left_rect),
    }
    match right {
        Some((name, icon)) => icon_tile(ui, right_rect, name, icon),
        None => dashed_placeholder(ui, right_rect),
    }
}

fn dashed_placeholder(ui: &mut Ui, rect: Rect) {
    let p = ui.painter();
    let r = rect.shrink(2.0);
    let stroke = Stroke::new(1.0, ui.visuals().weak_text_color());
    let mut x = r.left();
    while x < r.right() {
        let end = (x + 3.0).min(r.right());
        p.line_segment([Pos2::new(x, r.top()), Pos2::new(end, r.top())], stroke);
        p.line_segment(
            [Pos2::new(x, r.bottom()), Pos2::new(end, r.bottom())],
            stroke,
        );
        x += 5.0;
    }
    let mut y = r.top() + 3.0;
    while y < r.bottom() - 3.0 {
        let end = (y + 3.0).min(r.bottom() - 3.0);
        p.line_segment([Pos2::new(r.left(), y), Pos2::new(r.left(), end)], stroke);
        p.line_segment([Pos2::new(r.right(), y), Pos2::new(r.right(), end)], stroke);
        y += 5.0;
    }
}

#[cfg(test)]
mod tests {
    use super::{drag_target, mix_color, raindrop_half_height};
    use egui::{pos2, Color32, Rect};

    #[test]
    fn raindrop_tapers_gently_and_blends_to_the_rule() {
        assert!(raindrop_half_height(0.0, 0.42) > raindrop_half_height(0.2, 0.42));
        assert!(raindrop_half_height(0.2, 0.42) > raindrop_half_height(0.42, 0.42));
        assert!(raindrop_half_height(1.0, 0.42) <= 1.01);
        let start = mix_color(Color32::from_gray(56), Color32::from_gray(200), 0.0);
        let end = mix_color(Color32::from_gray(56), Color32::from_gray(200), 1.0);
        assert_eq!(start, Color32::from_gray(56));
        assert_eq!(end, Color32::from_gray(200));
    }

    #[test]
    fn nearest_cell_is_used_for_both_layouts() {
        let rows = [
            Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 20.0)),
            Rect::from_min_max(pos2(0.0, 24.0), pos2(100.0, 44.0)),
        ];
        assert_eq!(drag_target(&rows, pos2(50.0, 5.0)), 0);
        assert_eq!(drag_target(&rows, pos2(50.0, 40.0)), 1);
        let grid = [
            Rect::from_min_max(pos2(0.0, 0.0), pos2(50.0, 50.0)),
            Rect::from_min_max(pos2(54.0, 0.0), pos2(104.0, 50.0)),
            Rect::from_min_max(pos2(0.0, 54.0), pos2(50.0, 104.0)),
        ];
        assert_eq!(drag_target(&grid, pos2(80.0, 20.0)), 1);
        assert_eq!(drag_target(&grid, pos2(20.0, 90.0)), 2);
        assert_eq!(drag_target(&[], pos2(0.0, 0.0)), 0);
    }
}
