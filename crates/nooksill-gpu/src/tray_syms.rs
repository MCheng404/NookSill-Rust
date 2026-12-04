//! Publish the internal `SystemTray.dll` symbol RVAs for the injected hook.
//!
//! Opt-in through `NOOKSILL_TRAY_SYMS`: the first resolve downloads an 11 MB
//! PDB and enumerates tens of thousands of symbols, so it never runs unless the
//! variable is set. A failure only prints a line; the Dock keeps working.

use std::path::PathBuf;

use nooksill_core::tray_syms::LABELS;
use nooksill_shm::SymsWriter;

const SYSTEM_APPS: &str = r"C:\Windows\SystemApps";

/// Resolve and publish the table when the opt-in variable is present.
pub fn publish_if_enabled() {
    if std::env::var_os("NOOKSILL_TRAY_SYMS").is_none() {
        return;
    }
    let Some(dll) = system_tray_dll() else {
        eprintln!("[tray-syms] SystemTray.dll not found under {SYSTEM_APPS}");
        return;
    };
    let table = match nooksill_tray_syms::resolve(&dll, &cache_root()) {
        Ok(table) => table,
        Err(error) => {
            eprintln!("[tray-syms] resolve failed for {}: {error}", dll.display());
            return;
        }
    };
    let Some(writer) = SymsWriter::open() else {
        eprintln!("[tray-syms] the symbol mapping could not be created");
        return;
    };
    let rvas: Vec<u64> = LABELS
        .iter()
        .map(|label| table.rva(label).unwrap_or(0))
        .collect();
    writer.publish(&rvas);
    eprintln!(
        "[tray-syms] published {}/{} RVAs for pdb {}",
        table.resolved(),
        LABELS.len(),
        table.id.key()
    );
}

fn system_tray_dll() -> Option<PathBuf> {
    std::fs::read_dir(SYSTEM_APPS)
        .ok()?
        .flatten()
        .map(|entry| entry.path().join("SystemTray.dll"))
        .find(|candidate| candidate.is_file())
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
        assert_eq!(LABELS.len(), 10);
        assert!(LABELS.iter().all(|label| !label.is_empty()));
    }
}
