//! Folder contents for the Dock's fan / grid popup (pure ordering).
//!
//! Reading the directory lives in `nooksill-platform`; this module owns the
//! entry shape and the three sort modes so they can be tested without disk.

use std::time::SystemTime;

use crate::item::FolderSort;

/// One folder entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    /// Lowercase extension without the dot; empty for folders.
    pub ext: String,
    pub modified: Option<SystemTime>,
}

/// Sorts entries in place.
pub fn sort(entries: &mut [Entry], mode: FolderSort, asc: bool) {
    entries.sort_by(|a, b| {
        let ord = match mode {
            FolderSort::Name => natural_cmp(&a.name, &b.name),
            FolderSort::Kind => a
                .is_dir
                .cmp(&b.is_dir)
                .reverse()
                .then_with(|| a.ext.cmp(&b.ext))
                .then_with(|| natural_cmp(&a.name, &b.name)),
            FolderSort::Modified => a.modified.cmp(&b.modified),
        };
        if asc {
            ord
        } else {
            ord.reverse()
        }
    });
}

/// Natural, case-insensitive comparison (`StrCmpLogicalW`-like).
///
/// Digit runs compare by numeric value, so `file2` sorts before `file10`.
#[must_use]
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) => {
                if ca.is_ascii_digit() && cb.is_ascii_digit() {
                    let mut na = String::from(ca);
                    while ai.peek().is_some_and(char::is_ascii_digit) {
                        na.push(ai.next().unwrap_or_default());
                    }
                    let mut nb = String::from(cb);
                    while bi.peek().is_some_and(char::is_ascii_digit) {
                        nb.push(bi.next().unwrap_or_default());
                    }
                    let ta = na.trim_start_matches('0');
                    let tb = nb.trim_start_matches('0');
                    let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                    if ord != Ordering::Equal {
                        return ord;
                    }
                } else {
                    let la = ca.to_lowercase().next().unwrap_or(ca);
                    let lb = cb.to_lowercase().next().unwrap_or(cb);
                    let ord = la.cmp(&lb);
                    if ord != Ordering::Equal {
                        return ord;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, is_dir: bool, ext: &str) -> Entry {
        Entry {
            name: name.to_owned(),
            path: name.to_owned(),
            is_dir,
            ext: ext.to_owned(),
            modified: None,
        }
    }

    #[test]
    fn natural_order_keeps_numbers_numeric() {
        let mut v = vec![
            entry("file10.txt", false, "txt"),
            entry("file2.txt", false, "txt"),
            entry("File1.txt", false, "txt"),
        ];
        sort(&mut v, FolderSort::Name, true);
        assert_eq!(
            v.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["File1.txt", "file2.txt", "file10.txt"]
        );
    }

    #[test]
    fn kind_puts_folders_first() {
        let mut v = vec![
            entry("a.txt", false, "txt"),
            entry("B", true, ""),
            entry("c.png", false, "png"),
        ];
        sort(&mut v, FolderSort::Kind, true);
        assert_eq!(
            v.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["B", "c.png", "a.txt"]
        );
    }

    #[test]
    fn descending_reverses() {
        let mut v = vec![entry("a", false, ""), entry("b", false, "")];
        sort(&mut v, FolderSort::Name, false);
        assert_eq!(v[0].name, "b");
    }
}
