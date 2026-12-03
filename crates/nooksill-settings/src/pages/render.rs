//! Dispatch one settings page into the scrolling content area.

use super::widgets::Ctx;
use super::*;

pub(super) fn render_page(ctx: &mut Ctx<'_>, ui: &mut egui::Ui, page: Page) {
    match page {
        Page::General => general::page(ctx, ui),
        Page::Appearance => appearance::page(ctx, ui),
        Page::Position => position::page(ctx, ui),
        Page::Icons => icons::page(ctx, ui),
        Page::Interaction => interaction::page(ctx, ui),
        Page::Extras => extras::page(ctx, ui),
        Page::Effect => effect::page(ctx, ui),
        Page::Performance => performance::page(ctx, ui),
        Page::Items => items::page(ctx, ui),
        Page::Library => library::page(ctx, ui),
        Page::Add => add::page(ctx, ui),
        Page::UpdatePolicy => update::policy_page(ctx, ui),
        Page::UpdateNetwork => update::network_page(ctx, ui),
        Page::About => about::page(ctx, ui),
        Page::Extensions => extensions::page(ctx, ui),
    }
}
