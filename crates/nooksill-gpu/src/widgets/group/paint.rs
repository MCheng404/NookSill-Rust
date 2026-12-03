//! Group panel painter: cells, previews and arrows.

use super::*;

/// Offscreen entry point (`examples/panels_shot.rs`).
///
/// The icon texture map is empty, so this exercises the placeholder branch:
/// offscreen there is no shell icon to fetch.
pub fn paint_preview(
    ui: &mut egui::Ui,
    dark: bool,
    backdrop: Option<crate::frost::Backdrop>,
    title: &str,
    kids: &[GroupKid],
    hover: Option<usize>,
) {
    let empty: HashMap<usize, egui::TextureHandle> = HashMap::new();
    let _ = paint(
        ui,
        dark,
        backdrop,
        title,
        kids,
        &empty,
        hover,
        None,
        &FanSpec::default(),
        0.0,
        false,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "style, data, hover and release state belong to one painter"
)]
pub(super) fn paint(
    ui: &mut egui::Ui,
    dark: bool,
    backdrop: Option<crate::frost::Backdrop>,
    title: &str,
    kids: &[GroupKid],
    icons: &HashMap<usize, egui::TextureHandle>,
    hover: Option<usize>,
    released: Option<usize>,
    fan: &FanSpec,
    scroll: f32,
    folder: bool,
) -> (Vec<GroupAction>, bool) {
    let rect = ui.max_rect();
    // Shared panel style: base fill, overlay, hairline, three text tiers.
    let radius = if fan.grid_radius > 0.0 {
        fan.grid_radius.round().clamp(0.0, 40.0) as u8
    } else {
        PanelStyle::R_PANEL
    };
    let style = PanelStyle::current(dark, backdrop.is_some()).with_glass(fan.grid_opacity, radius);
    let (ink, faint, border) = (style.ink(), style.ink_sub(), style.border());
    // The fallback glyph takes the themed accent, like every other glyph call;
    // a hardcoded blue here ignored the user's colour.
    let accent = crate::widgets::style::accent().unwrap_or(ui.visuals().selection.bg_fill);
    let painter = ui.painter();
    style.paint_base(painter, rect);
    painter.rect_filled(rect, CornerRadius::same(style.radius), style.overlay());
    painter.rect_stroke(
        rect,
        CornerRadius::same(style.radius),
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    let bw = if folder { 132.0 } else { 84.0 };
    crate::text::draw_truncated(
        painter,
        egui::pos2(rect.left() + PAD, rect.top() + PAD + 2.0),
        Align2::LEFT_TOP,
        title,
        rect.width() - 2.0 * PAD - bw - 16.0,
        15.0,
        ink,
    );

    // "Dissolve group" in the header, or "Open in Explorer" for a folder.
    let mut actions = Vec::new();
    let dissolve;
    {
        let label = if folder {
            nooksill_core::i18n::t("Open in Explorer")
        } else {
            nooksill_core::i18n::t("Dissolve group")
        };
        let bh = 26.0;
        let br = EguiRect::from_min_size(
            egui::pos2(rect.right() - PAD - bw, rect.top() + PAD),
            egui::vec2(bw, bh),
        );
        let id = if folder {
            "folder-open"
        } else {
            "group-dissolve"
        };
        let resp = ui.interact(br, egui::Id::unique(id), egui::Sense::click());
        style.paint_glass(painter, br, br.height() * 0.5, backdrop, resp.hovered());
        painter.text(
            br.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(12.0),
            ink,
        );
        dissolve = if folder {
            if resp.clicked() {
                actions.push(GroupAction::OpenFolder);
            }
            false
        } else {
            resp.clicked()
        };
    }

    // Child grid. In grid mode the rows scroll, so everything below the
    // header is clipped to the viewport; the header button stays above it.
    let clip = (!fan.fan).then(|| {
        EguiRect::from_min_max(
            egui::pos2(rect.left() + PAD, rect.top() + HEADER_H),
            egui::pos2(rect.right() - PAD, rect.bottom() - PAD),
        )
    });
    let clipped = painter.with_clip_rect(clip.unwrap_or(rect));
    let painter = if clip.is_some() { &clipped } else { painter };
    for (k, kid) in kids.iter().enumerate() {
        let Some((cx, cy, cw, ch)) = cell_rect_at(k, kids.len(), fan, scroll) else {
            continue;
        };
        let cell = EguiRect::from_min_size(egui::pos2(cx, cy), egui::vec2(cw, ch));
        let hovered = hover == Some(k);
        if hovered {
            style.paint_glass(painter, cell, f32::from(PanelStyle::R_CARD), backdrop, true);
        }
        // The last fan row is a round "open in Explorer" button.
        if kid.role == KidRole::OpenFolder {
            let d = ICON_S * 0.8;
            let centre = cell.center();
            let fill = if hovered {
                accent
            } else if dark {
                egui::Color32::from_rgb(62, 64, 72)
            } else {
                egui::Color32::from_rgb(236, 237, 243)
            };
            painter.circle_filled(centre, d / 2.0, fill);
            let c = if hovered { egui::Color32::WHITE } else { ink };
            let u = d * 0.19;
            painter.line_segment(
                [
                    egui::pos2(centre.x - u, centre.y + u),
                    egui::pos2(centre.x + u, centre.y - u),
                ],
                Stroke::new((d * 0.075).max(1.5), c),
            );
            painter.line_segment(
                [
                    egui::pos2(centre.x + u - d * 0.2, centre.y - u),
                    egui::pos2(centre.x + u, centre.y - u),
                ],
                Stroke::new((d * 0.075).max(1.5), c),
            );
            painter.line_segment(
                [
                    egui::pos2(centre.x + u, centre.y - u),
                    egui::pos2(centre.x + u, centre.y - u + d * 0.2),
                ],
                Stroke::new((d * 0.075).max(1.5), c),
            );
            continue;
        }
        // Icon.
        if let Some(tex) = icons.get(&k) {
            painter.image(
                tex.id(),
                cell,
                // UVs are normalized 0..1, not pixel sizes. The id returned
                // by `load_texture` covers the whole atlas region, so
                // writing 0..60 would sample one corner and blow the icon
                // up 60x.
                EguiRect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            // Without a shell icon, draw the built-in glyph for the kind;
            // a name initial is unreadable at 20 px and cannot tell items
            // with the same name apart.
            crate::glyph::paint_kind(
                painter,
                cell,
                kid.kind,
                crate::glyph::IconStyle::new(
                    Color32::WHITE,
                    accent,
                    crate::glyph::IconState::default(),
                ),
                dark,
            );
        }
        // Name. The `Fan{Bg,Fg}` colours and `FanCut` shape only apply when a
        // plate colour is configured; `-1` keeps the bare text of the grid.
        let name_centre = egui::pos2(cell.center().x, cell.bottom() + 16.0);
        let name_w = cw - 8.0;
        let name_ink = fan.ink(dark, faint);
        if let Some(bg) = fan.plate(dark) {
            let plate = EguiRect::from_center_size(name_centre, egui::vec2(name_w, 18.0));
            painter.rect_filled(plate, CornerRadius::same(5), bg);
        }
        crate::text::draw_truncated(
            painter,
            name_centre,
            Align2::CENTER_CENTER,
            &kid.name,
            name_w - 4.0,
            11.5,
            name_ink,
        );
        // Running indicator dot.
        if kid.running {
            painter.circle_filled(
                egui::pos2(cell.center().x, cell.bottom() + 30.0),
                3.0,
                crate::widgets::style::success(),
            );
        }
        // The x in the top-right corner on hover removes the child.
        //
        // It must stay fully inside `cell_rect`: the x is only drawn while
        // `hover == Some(k)`, and `hover` comes from `hit_at` using
        // `cell_rect`. Outside the cell the cursor would clear the hover,
        // the x would vanish, and it could never be clicked.
        if hovered && !folder {
            let cr = EguiRect::from_min_size(
                egui::pos2(cell.right() - 18.0, cell.top() + 2.0),
                egui::vec2(16.0, 16.0),
            );
            let resp = ui.interact(cr, egui::Id::unique(("group-x", k)), egui::Sense::click());
            painter.circle_filled(cr.center(), 8.0, faint.linear_multiply(0.55));
            painter.line_segment(
                [
                    egui::pos2(cr.center().x - 3.5, cr.center().y - 3.5),
                    egui::pos2(cr.center().x + 3.5, cr.center().y + 3.5),
                ],
                Stroke::new(1.6, ink),
            );
            painter.line_segment(
                [
                    egui::pos2(cr.center().x + 3.5, cr.center().y - 3.5),
                    egui::pos2(cr.center().x - 3.5, cr.center().y + 3.5),
                ],
                Stroke::new(1.6, ink),
            );
            if resp.clicked() {
                actions.push(GroupAction::Remove(k));
            }

            // Reorder arrows in the top-left corner, same rule as the x:
            // fully inside `cell_rect`, else the hover is lost and the
            // button disappears under the cursor.
            if k > 0 {
                let r = EguiRect::from_min_size(
                    egui::pos2(cell.left() + 2.0, cell.top() + 2.0),
                    egui::vec2(16.0, 16.0),
                );
                if arrow_button(ui, painter, r, -1, faint, ink, k) {
                    actions.push(GroupAction::Move(k, -1));
                }
            }
            if k + 1 < kids.len() {
                let r = EguiRect::from_min_size(
                    egui::pos2(cell.left() + 20.0, cell.top() + 2.0),
                    egui::vec2(16.0, 16.0),
                );
                if arrow_button(ui, painter, r, 1, faint, ink, k) {
                    actions.push(GroupAction::Move(k, 1));
                }
            }
        }
    }

    // Released on the icon (not on a small button) means launch. The cell
    // hit at release is used so a click fires once.
    if let Some(k) = released {
        if kids
            .get(k)
            .is_some_and(|kid| kid.role == KidRole::OpenFolder)
        {
            actions.push(GroupAction::OpenFolder);
        } else {
            let touched = actions.iter().any(|a| match a {
                GroupAction::Launch(i) | GroupAction::Remove(i) | GroupAction::Move(i, _) => {
                    *i == k
                }
                _ => false,
            });
            if !touched {
                actions.push(GroupAction::Launch(k));
            }
        }
    }

    (actions, dissolve)
}

/// A round arrow button. Returns whether it was clicked this frame.
pub(super) fn arrow_button(
    ui: &egui::Ui,
    painter: &egui::Painter,
    rect: EguiRect,
    dir: i32,
    bg: Color32,
    ink: Color32,
    kid: usize,
) -> bool {
    let resp = ui.interact(
        rect,
        egui::Id::unique(("group-arrow", kid, dir)),
        egui::Sense::click(),
    );
    painter.circle_filled(rect.center(), 8.0, bg.linear_multiply(0.55));
    let c = rect.center();
    // The sign matters: `dir = -1` draws "<" and `dir = +1` draws ">".
    // Without it both arrows point the same way.
    let d = -3.0 * dir as f32;
    painter.line_segment(
        [egui::pos2(c.x + d, c.y - 3.5), egui::pos2(c.x - d, c.y)],
        Stroke::new(1.6, ink),
    );
    painter.line_segment(
        [egui::pos2(c.x - d, c.y), egui::pos2(c.x + d, c.y + 3.5)],
        Stroke::new(1.6, ink),
    );
    resp.clicked()
}
