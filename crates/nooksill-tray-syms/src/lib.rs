//! Symbol resolution for the unpublished SystemTray interfaces.
//!
//! The tray-overflow-list approach reads tray icons through internal WinRT
//! interfaces whose IIDs, vtables and getters exist only as PDB symbols. This
//! crate turns the installed `SystemTray.dll` into a table of RVAs, caching both
//! the downloaded PDB and the resolved table per build.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

mod pdb;
mod symbols;

pub use pdb::PdbId;
pub use symbols::TARGETS;

/// Failure modes of the resolver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SymError {
    #[error("the image has no CodeView record")]
    Image,
    #[error("the symbol cache could not be written")]
    Io,
    #[error("the symbol server could not be reached")]
    Network,
    #[error("DbgHelp could not load the module or its symbols")]
    Symbols,
    #[error("at least one required symbol is missing from this build")]
    Incomplete,
}

/// RVAs of the internal tray symbols for one `SystemTray.dll` build.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TraySymbols {
    pub id: PdbId,
    pub rvas: BTreeMap<String, u64>,
}

impl TraySymbols {
    /// RVA of one target label from [`TARGETS`].
    #[must_use]
    pub fn rva(&self, label: &str) -> Option<u64> {
        self.rvas.get(label).copied()
    }

    /// How many of the required targets resolved.
    #[must_use]
    pub fn resolved(&self) -> usize {
        self.rvas.len()
    }
}

/// Resolve every target, downloading the PDB once per build.
pub fn resolve(dll: &Path, cache_root: &Path) -> Result<TraySymbols, SymError> {
    let id = pdb::pdb_id(dll)?;
    let dir = pdb::cache_dir(cache_root, &id);
    if let Some(cached) = read_cache(&dir, &id) {
        return Ok(cached);
    }
    pdb::ensure_pdb(&id, &dir)?;
    let rvas = symbols::resolve(dll, &dir)?;
    if rvas.len() < TARGETS.len() {
        return Err(SymError::Incomplete);
    }
    let table = TraySymbols { id, rvas };
    write_cache(&dir, &table);
    Ok(table)
}

fn cache_file(dir: &Path) -> PathBuf {
    dir.join("tray-symbols.txt")
}

fn read_cache(dir: &Path, id: &PdbId) -> Option<TraySymbols> {
    let raw = std::fs::read_to_string(cache_file(dir)).ok()?;
    let mut rvas = BTreeMap::new();
    for line in raw.lines() {
        let (label, value) = line.split_once('=')?;
        rvas.insert(label.to_owned(), value.parse().ok()?);
    }
    (rvas.len() == TARGETS.len()).then(|| TraySymbols {
        id: id.clone(),
        rvas,
    })
}

fn write_cache(dir: &Path, table: &TraySymbols) {
    let body = table
        .rvas
        .iter()
        .map(|(label, rva)| format!("{label}={rva}"))
        .collect::<Vec<_>>()
        .join("\n");
    let _ = std::fs::write(cache_file(dir), format!("{body}\n"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> TraySymbols {
        TraySymbols {
            id: PdbId {
                guid: "A".repeat(32),
                age: 2,
            },
            rvas: TARGETS
                .iter()
                .enumerate()
                .map(|(index, (label, _))| ((*label).to_owned(), index as u64))
                .collect(),
        }
    }

    #[test]
    fn the_cache_round_trips_a_full_table() {
        let dir = std::env::temp_dir().join("nooksill-syms-round-trip");
        std::fs::create_dir_all(&dir).unwrap();
        let written = table();
        write_cache(&dir, &written);
        let read = read_cache(&dir, &written.id).expect("cache");
        assert_eq!(read.rvas, written.rvas);
        assert_eq!(read.resolved(), TARGETS.len());
        let _ = std::fs::remove_file(cache_file(&dir));
    }

    #[test]
    fn a_short_cache_is_ignored() {
        let dir = std::env::temp_dir().join("nooksill-syms-short");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(cache_file(&dir), "only-one=1\n").unwrap();
        assert!(read_cache(&dir, &PdbId::default()).is_none());
        let _ = std::fs::remove_file(cache_file(&dir));
    }

    #[test]
    fn a_label_lookup_returns_its_rva() {
        let written = table();
        assert_eq!(written.rva(TARGETS[0].0), Some(0));
        assert_eq!(written.rva("not a target"), None);
    }
}
