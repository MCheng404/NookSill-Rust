//! Publish the internal `SystemTray.dll` symbol RVAs for the injected hook.
//!
//! Opt-in through `NOOKSILL_TRAY_SYMS`: the first resolve downloads an 11 MB
//! PDB and enumerates tens of thousands of symbols, so it never runs unless the
//! variable is set. A failure only prints a line; the Dock keeps working.

use std::path::PathBuf;

use nooksill_core::tray_syms::LABELS;
use nooksill_shm::SymsWriter;

/// Resolve and publish the table when the opt-in variable is present.
pub fn publish_if_enabled() -> bool {
    if std::env::var_os("NOOKSILL_TRAY_SYMS").is_none() {
        return false;
    }
    let table = match nooksill_tray_syms::resolve_all(&cache_root()) {
        Ok(table) => table,
        Err(error) => {
            eprintln!("[tray-syms] resolve failed: {error}");
            return false;
        }
    };
    let Some(writer) = SymsWriter::open() else {
        eprintln!("[tray-syms] the symbol mapping could not be created");
        return false;
    };
    // The two hook targets stay zero unless the detour is explicitly enabled:
    // patching live code inside explorer has already cost two desktop crashes.
    // `NOOKSILL_TRAY_DETOUR=show` patches only the click path, which is how the
    // repeated layout call gets bisected away.
    let mode = std::env::var("NOOKSILL_TRAY_DETOUR").unwrap_or_default();
    let rvas: Vec<u64> = LABELS
        .iter()
        .enumerate()
        .map(|(index, label)| {
            let rva = table.rva(label).unwrap_or(0);
            let wanted = match index {
                0 => !mode.is_empty(),
                1 => mode == "all",
                _ => true,
            };
            if wanted {
                rva
            } else {
                0
            }
        })
        .collect();
    writer.publish(&rvas);
    eprintln!(
        "[tray-syms] detour mode: {}",
        if mode.is_empty() { "off" } else { &mode }
    );
    // Prove the mapping is writable from the Dock side before blaming the
    // injected copy: this bump must show up in `tray_probe`.
    writer.bump_hook_calls();
    eprintln!(
        "[tray-syms] published {}/{} RVAs",
        table.resolved(),
        LABELS.len()
    );
    true
}

fn cache_root() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map_or_else(|| PathBuf::from("."), PathBuf::from)
        .join("NookSill")
        .join("symbols")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_root_sits_under_local_app_data() {
        let root = cache_root();
        assert!(root.ends_with(std::path::Path::new("NookSill").join("symbols")));
    }

    #[test]
    fn the_publish_order_follows_the_shared_labels() {
        assert_eq!(LABELS.len(), 19);
        assert!(LABELS.iter().all(|label| !label.is_empty()));
    }
}
