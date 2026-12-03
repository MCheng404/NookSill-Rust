//! Pure text-buffer helpers for the inline rename field.
//!
//! The caret is a byte index that always lands on a UTF-8 character boundary,
//! so a Chinese name edits one character at a time like a Latin one.

/// Longest rename, in characters.
pub(crate) const RENAME_MAX: usize = 40;

/// Largest char boundary at or below `at`, so slicing never panics.
#[must_use]
pub(crate) fn boundary_at(s: &str, at: usize) -> usize {
    let mut i = at.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Inserts `c` at `at`; returns the new caret.
///
/// Refused (and the caret returned unchanged) when the buffer already holds
/// `max` characters: the limit counts characters, not bytes, so a Chinese
/// name gets the same room as a Latin one.
pub(crate) fn insert_at(buf: &mut String, at: usize, c: char, max: usize) -> usize {
    let at = boundary_at(buf, at);
    if buf.chars().count() >= max {
        return at;
    }
    buf.insert(at, c);
    at + c.len_utf8()
}

/// Inserts a whole string (an IME commit) at `at`; returns the new caret.
///
/// The commit is taken as one unit: half of a pinyin syllable would be
/// worse than nothing.
pub(crate) fn insert_str_at(buf: &mut String, at: usize, text: &str, max: usize) -> usize {
    let at = boundary_at(buf, at);
    if text.is_empty() || buf.chars().count() + text.chars().count() > max {
        return at;
    }
    buf.insert_str(at, text);
    at + text.len()
}

/// Deletes the character before `at`; returns the new caret.
pub(crate) fn backspace_at(buf: &mut String, at: usize) -> usize {
    let at = boundary_at(buf, at);
    let Some((prev, _)) = buf[..at].char_indices().next_back() else {
        return at;
    };
    buf.replace_range(prev..at, "");
    prev
}

/// Deletes the character at `at`; the caret stays put.
pub(crate) fn delete_at(buf: &mut String, at: usize) -> usize {
    let at = boundary_at(buf, at);
    let Some(c) = buf[at..].chars().next() else {
        return at;
    };
    buf.replace_range(at..at + c.len_utf8(), "");
    at
}

/// Moves the caret one character, or returns `at` at either end.
#[must_use]
pub(crate) fn move_cur(buf: &str, at: usize, forward: bool) -> usize {
    let at = boundary_at(buf, at);
    if forward {
        buf[at..].chars().next().map_or(at, |c| at + c.len_utf8())
    } else {
        buf[..at].char_indices().next_back().map_or(at, |(i, _)| i)
    }
}

/// Caret after Home (`false`) or End (`true`).
#[must_use]
pub(crate) fn caret_edge(buf: &str, to_end: bool) -> usize {
    if to_end {
        buf.len()
    } else {
        0
    }
}
