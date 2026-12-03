//! Content search over every settings page, not just the navigation labels.

use super::Page;

include!(concat!(env!("OUT_DIR"), "/search_index.rs"));

fn keys(page: Page) -> &'static [&'static str] {
    let name = format!("{page:?}");
    SEARCH_INDEX
        .iter()
        .find(|(n, _)| *n == name)
        .map_or(&[], |(_, keys)| *keys)
}

/// Whether any card title, row label, hint or option on `page` matches.
pub(super) fn page_matches(page: Page, filter: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    keys(page).iter().any(|key| matches_key(key, filter))
}

fn matches_key(key: &&'static str, filter: &str) -> bool {
    key.to_lowercase().contains(filter)
        || nooksill_core::i18n::t(key).to_lowercase().contains(filter)
}

/// One representative hit per page, preferring the translated label.
pub(super) fn hits(filter: &str) -> Vec<(Page, &'static str)> {
    if filter.is_empty() {
        return Vec::new();
    }
    Page::ALL
        .into_iter()
        .filter_map(|page| {
            keys(page)
                .iter()
                .find(|key| matches_key(key, filter))
                .map(|key| (page, nooksill_core::i18n::t(key)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_a_control_that_is_not_in_the_navigation() {
        // "Reflection" is a card title on Effect, never a nav label.
        let filter = "reflection";
        assert!(page_matches(Page::Effect, filter));
        assert!(hits(filter).iter().any(|(page, _)| *page == Page::Effect));
    }

    #[test]
    fn every_page_has_an_index_entry() {
        for page in Page::ALL {
            assert!(!keys(page).is_empty(), "{page:?} missing from search index");
        }
    }
}
