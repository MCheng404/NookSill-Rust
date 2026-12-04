//! Card frame and card skeleton: a page is a stack of `card()` calls.

use super::motion::magnet_offset;
use super::*;

/// Card tint, painted by the frame or by hand over a glass slice.
///
/// The flat tint is 215/255, which over a backdrop slice leaves only 1-3 levels
/// of difference - measured, and indistinguishable from no glass at all. The
/// glass variant drops to 170/160 instead; the host hands over an already washed
/// surface, so the card keeps its contrast range and the weak row labels stay
/// readable at the bright end of a wallpaper.
fn card_fill(dark: bool, glass: bool) -> Color32 {
    match (dark, glass) {
        (true, true) => Color32::from_rgba_unmultiplied(33, 34, 40, 170),
        (false, true) => Color32::from_rgba_unmultiplied(255, 255, 255, 160),
        (true, false) => palette::dark_card(),
        (false, false) => palette::light_card(),
    }
}

/// Card frame: translucent fill, large radius, soft shadow, 1 px hairline.
///
/// A translucent fill lets the blur through but dissolves the edge, so the
/// stroke draws the boundary while the shadow keeps the card floating.
///
/// With `glass`, the fill is left out: the backdrop slice and the tint are
/// painted inside the frame instead, because a frame fill would sit under the
/// slice and hide it.
fn card_frame(ui: &Ui, glass: bool) -> egui::Frame {
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(if glass {
            Color32::TRANSPARENT
        } else {
            card_fill(dark, false)
        })
        .stroke(egui::Stroke::new(
            1.0,
            if dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 20)
            } else {
                Color32::from_rgba_unmultiplied(23, 26, 35, 16)
            },
        ))
        .corner_radius(egui::CornerRadius::same(18))
        .inner_margin(egui::Margin::symmetric(16, 12))
        // `spread` must stay 0: it grows the shadow rect without growing the
        // radius, so a dark rim leaks through the antialiased corner arc.
        // Density comes from alpha and blur instead.
        .shadow(egui::Shadow {
            offset: [0, 8],
            blur: 22,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 90 } else { 16 }),
        })
}

/// One card: title, optional note, then the content closure.
pub(crate) fn card<R>(
    ctx: &mut Ctx<'_>,
    ui: &mut Ui,
    title: &str,
    note: &str,
    add: impl FnOnce(&mut Ctx<'_>, &mut Ui) -> R,
) -> R {
    card_impl(ctx, ui, title, note, |_, _| {}, add)
}

/// Card with controls aligned to the far right of its title row.
pub(crate) fn card_with_header<R>(
    ctx: &mut Ctx<'_>,
    ui: &mut Ui,
    title: &str,
    note: &str,
    header: impl FnOnce(&mut Ctx<'_>, &mut Ui),
    add: impl FnOnce(&mut Ctx<'_>, &mut Ui) -> R,
) -> R {
    card_impl(ctx, ui, title, note, header, add)
}

fn card_impl<R>(
    ctx: &mut Ctx<'_>,
    ui: &mut Ui,
    title: &str,
    note: &str,
    header: impl FnOnce(&mut Ctx<'_>, &mut Ui),
    add: impl FnOnce(&mut Ctx<'_>, &mut Ui) -> R,
) -> R {
    // Magnet pull moves the whole card, controls included, because they are
    // laid out inside the offset child UI. Decay uses the height measured last
    // frame, with an estimate of 300 on the first frame.
    let avail_w = ui.available_width();
    let base_min = ui.cursor().min;
    let prev_h = ctx
        .state
        .card_h_prev
        .iter()
        .find(|(p, _)| (*p - base_min).length() < 1.0)
        .map(|(_, h)| *h);
    let base = egui::Rect::from_min_size(base_min, egui::vec2(avail_w, prev_h.unwrap_or(300.0)));
    let off = magnet_offset(ui, base, 3.5, 90.0);

    // `new_child` does not advance the parent cursor, so the real height is
    // pushed afterwards; the 3 px magnet offset must not enter layout or it
    // would accumulate card by card.
    let mut card_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                base_min + off,
                egui::vec2(avail_w, ui.available_height()),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    // Cards must always span the full width: a `Frame` shrinks to its content,
    // so a card holding one short label would collapse into a small block.
    let glass = ctx.glass;
    let dark = card_ui.visuals().dark_mode;
    let frame = card_frame(&card_ui, glass.is_some());
    let inner = frame
        .show(&mut card_ui, |ui| {
            let card_rect = base.translate(off);
            if let Some(g) = glass {
                g(ui.painter(), card_rect, 18.0);
                ui.painter().rect_filled(
                    card_rect,
                    egui::CornerRadius::same(18),
                    card_fill(dark, true),
                );
            }
            // Keep the card's single fill from reading as flat acrylic. Use
            // the card's own rect: the frame child's clip rect is the scroll
            // viewport and would spill the glow over the navigation column.
            crate::glow::paint(
                ui,
                card_rect,
                18.0,
                ctx.state.glow,
                ctx.cfg.get_i32(nooksill_core::config::Key::GLOW_STRENGTH),
            );
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).size(14.5).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    header(ctx, ui);
                });
            });
            // A card repeating the page subtitle adds noise and pushes the
            // first control down; the header already carries that sentence.
            if !note.is_empty() && note != ctx.state.page.subtitle() {
                ui.label(RichText::new(note).small().weak());
            }
            ui.add_space(6.0);
            add(ctx, ui)
        })
        .inner;

    ctx.state
        .card_h
        .push((base_min, card_ui.min_rect().height()));
    ui.advance_cursor_after_rect(egui::Rect::from_min_size(
        base_min,
        egui::vec2(avail_w, card_ui.min_rect().height()),
    ));
    // Spacing between cards is explicit; `item_spacing` would also change the
    // gaps inside a card.
    ui.add_space(CARD_GAP);
    inner
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The flat tint is opaque enough to swallow the backdrop slice, so the
    /// glass variant must stay lighter or the feature is invisible.
    #[test]
    fn a_glass_card_is_lighter_than_a_flat_card() {
        for dark in [true, false] {
            assert!(card_fill(dark, true).a() < card_fill(dark, false).a());
        }
    }
}
