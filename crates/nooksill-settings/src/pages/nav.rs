//! Two-level navigation: primary entries and the content tabs they expand to.
//!
//! A group temporarily turns the navigation column into its own tab strip; the
//! page enum still names the content shown on the right, so a page keeps one
//! renderer no matter how it was reached.

use super::{Page, SettingsState};

/// A primary entry that owns a set of content pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavGroup {
    Look,
    Behaviour,
    Content,
    System,
}

impl NavGroup {
    pub const ALL: [NavGroup; 4] = [
        NavGroup::Look,
        NavGroup::Behaviour,
        NavGroup::Content,
        NavGroup::System,
    ];

    /// Primary navigation label; group labels are not page titles.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            NavGroup::Look => nooksill_core::i18n::t("Look & feel"),
            NavGroup::Behaviour => nooksill_core::i18n::t("Behaviour"),
            NavGroup::Content => nooksill_core::i18n::t("Content & library"),
            NavGroup::System => nooksill_core::i18n::t("System"),
        }
    }

    /// Tabs shown while the group is open, in navigation order.
    ///
    /// Grouped by intent, not by module: what it looks like, how it behaves,
    /// what it holds, and how it updates.
    #[must_use]
    pub fn tabs(self) -> &'static [Page] {
        match self {
            NavGroup::Look => &[Page::Appearance, Page::Effect, Page::Icons],
            NavGroup::Behaviour => &[Page::Position, Page::Interaction, Page::Extras],
            NavGroup::Content => &[Page::Items, Page::Library, Page::Add],
            NavGroup::System => &[Page::Performance, Page::UpdatePolicy, Page::UpdateNetwork],
        }
    }

    /// Whether a page renders the live Dock preview above the cards.
    ///
    /// Extras is included for its widget strip and reflection sketch; the
    /// timing-only Behaviour pages keep their controls at the top.
    #[must_use]
    pub fn shows_preview(page: Page) -> bool {
        matches!(
            page,
            Page::Appearance | Page::Icons | Page::Effect | Page::Extras
        )
    }

    /// The group owning `page`, if the page is never a primary entry.
    #[must_use]
    pub fn containing(page: Page) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.tabs().contains(&page))
    }
}

/// One row of the primary navigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavItem {
    Page(Page),
    Group(NavGroup),
}

impl NavItem {
    /// Order of the primary column. Group entries replace the pages they own.
    pub const PRIMARY: [NavItem; 7] = [
        NavItem::Group(NavGroup::Look),
        NavItem::Page(Page::General),
        NavItem::Group(NavGroup::Behaviour),
        NavItem::Group(NavGroup::Content),
        NavItem::Group(NavGroup::System),
        NavItem::Page(Page::Extensions),
        NavItem::Page(Page::About),
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            NavItem::Page(p) => p.title(),
            NavItem::Group(g) => g.label(),
        }
    }

    /// Matches the label or any card title, row label, hint and option on the
    /// page, so searching a buried control still surfaces its owner.
    #[must_use]
    pub fn matches(self, filter: &str) -> bool {
        if filter.is_empty() {
            return true;
        }
        let own = self.label().to_lowercase().contains(filter);
        match self {
            NavItem::Page(p) => own || super::search::page_matches(p, filter),
            NavItem::Group(g) => {
                own || g
                    .tabs()
                    .iter()
                    .any(|p| super::search::page_matches(*p, filter))
            }
        }
    }

    /// Page shown first when this entry is opened.
    #[must_use]
    pub fn entry_page(self) -> Page {
        match self {
            NavItem::Page(p) => p,
            NavItem::Group(g) => g.tabs()[0],
        }
    }

    /// Primary entry whose tab strip contains `page`, or the page itself.
    #[must_use]
    pub fn for_page(page: Page) -> Self {
        match NavGroup::containing(page) {
            Some(g) => NavItem::Group(g),
            None => NavItem::Page(page),
        }
    }

    /// Whether this entry is the highlight for `page`.
    #[must_use]
    pub fn owns(self, page: Page) -> bool {
        match self {
            NavItem::Page(p) => p == page,
            NavItem::Group(g) => g.tabs().contains(&page),
        }
    }
}

/// Re-derive the primary entry only when page and highlight disagree.
/// A return keeps them in step, so the group is not reopened.
pub(super) fn normalize_nav(state: &mut SettingsState) {
    let in_sync = match state.sub {
        Some(g) => g.tabs().contains(&state.page),
        None => state.primary.owns(state.page),
    };
    if !in_sync {
        state.primary = NavItem::for_page(state.page);
        state.sub = NavGroup::containing(state.page);
    }
}
