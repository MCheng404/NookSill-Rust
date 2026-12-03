//! Reads a folder for the Dock's fan / grid popup.
//!
//! Ordering lives in `nooksill_core::folder`; this module only touches disk.

use nooksill_core::folder::{self, Entry};
use nooksill_core::item::FolderSort;

/// Upper bound of entries kept. Upstream allows 300; icons for 300 entries
/// would be the bigger cost, so the panel caps at 128.
pub const MAX_ENTRIES: usize = 128;

/// Lists `path`, sorted for `sort` / `asc`.
///
/// Hidden and system entries are skipped, as are names starting with a dot.
/// Unreadable entries are skipped rather than aborting the whole listing.
#[must_use]
pub fn list(path: &str, sort: FolderSort, asc: bool) -> Vec<Entry> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    let Ok(read) = std::fs::read_dir(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in read.flatten() {
        if out.len() >= MAX_ENTRIES {
            break;
        }
        let name = item.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(meta) = item.metadata() else {
            continue;
        };
        let attr = meta.file_attributes();
        if attr & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 {
            continue;
        }
        let is_dir = meta.is_dir();
        let ext = if is_dir {
            String::new()
        } else {
            std::path::Path::new(&name)
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        };
        out.push(Entry {
            name,
            path: item.path().to_string_lossy().into_owned(),
            is_dir,
            ext,
            modified: meta.modified().ok(),
        });
    }
    folder::sort(&mut out, sort, asc);
    out
}
