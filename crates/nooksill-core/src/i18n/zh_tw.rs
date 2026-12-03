//! Traditional Chinese (Taiwan) translations.
//!
//! Generated from zh-CN with OpenCC `s2twp`, plus two Taiwan idioms:
//! with two idiom overrides (window and screen-capture terms). Sorted by
//! English key like every other table; no key falls back to English.

mod first;
mod second;

/// Two sorted segments concatenated at compile time; the public table stays one slice.
pub const TEXT: &[(&str, &str)] = &{
    const N: usize = first::TEXT.len() + second::TEXT.len();
    let mut rows = [("", ""); N];
    let mut i = 0;
    while i < first::TEXT.len() {
        rows[i] = first::TEXT[i];
        i += 1;
    }
    let mut j = 0;
    while j < second::TEXT.len() {
        rows[i + j] = second::TEXT[j];
        j += 1;
    }
    rows
};
