//! Symbol resolution for the unpublished tray interfaces.
//!
//! The tray-overflow-list approach reads tray icons through internal WinRT
//! interfaces whose IIDs, vtables and getters exist only as PDB symbols. This
//! crate turns the installed modules into a table of RVAs, caching both the
//! downloaded PDB and the resolved table per build.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

mod pdb;
mod symbols;

pub use pdb::PdbId;
pub use symbols::{enumerate, SYSTEM_TRAY_TARGETS, XAML_TARGETS};

/// One module name with its own target table.
pub type Module = (
    &'static str,
    &'static [(&'static str, &'static [&'static str])],
);

/// Every module the tray reader needs, with its own target table.
pub const MODULES: [Module; 2] = [
    ("SystemTray.dll", &SYSTEM_TRAY_TARGETS),
    ("Windows.UI.Xaml.dll", &XAML_TARGETS),
];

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

/// RVAs of the internal tray symbols for the installed build.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TraySymbols {
    pub ids: Vec<PdbId>,
    pub rvas: BTreeMap<String, u64>,
}

impl TraySymbols {
    /// RVA of one label from the shared table.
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

/// Resolve one module; the single-module entry point used by the probe.
pub fn resolve(dll: &Path, cache_root: &Path) -> Result<TraySymbols, SymError> {
    let id = pdb::pdb_id(dll)?;
    let dir = pdb::cache_dir(cache_root, &id);
    let targets: &[(&str, &[&str])] = MODULES
        .iter()
        .find(|(name, _)| {
            dll.file_name()
                .is_some_and(|file| file.eq_ignore_ascii_case(name))
        })
        .map_or(&SYSTEM_TRAY_TARGETS, |(_, targets)| targets);
    let rvas = resolve_module(dll, &id, &dir, targets)?;
    Ok(TraySymbols {
        ids: vec![id],
        rvas,
    })
}

/// Resolve every module the tray reader needs and merge the tables.
///
/// A module that fails is skipped instead of failing the whole call: the tray
/// detour only needs `SystemTray.dll`, and a background Windows update must not
/// take the probe down by invalidating the XAML cache.
pub fn resolve_all(cache_root: &Path) -> Result<TraySymbols, SymError> {
    let mut ids = Vec::new();
    let mut rvas = BTreeMap::new();
    let mut any = false;
    for (name, targets) in MODULES {
        let Some(dll) = module_path(name) else {
            continue;
        };
        let Ok(id) = pdb::pdb_id(&dll) else {
            continue;
        };
        let dir = pdb::cache_dir(cache_root, &id);
        if let Ok(table) = resolve_module(&dll, &id, &dir, targets) {
            rvas.extend(table);
            any = true;
        }
        ids.push(id);
    }
    if !any {
        return Err(SymError::Symbols);
    }
    Ok(TraySymbols { ids, rvas })
}

/// Installed location of one module.
#[must_use]
pub fn module_path(name: &str) -> Option<PathBuf> {
    if name.eq_ignore_ascii_case("SystemTray.dll") {
        return std::fs::read_dir(r"C:\Windows\SystemApps")
            .ok()?
            .flatten()
            .map(|entry| entry.path().join(name))
            .find(|candidate| candidate.is_file());
    }
    let candidate = PathBuf::from(r"C:\Windows\System32").join(name);
    candidate.is_file().then_some(candidate)
}

fn resolve_module(
    dll: &Path,
    id: &PdbId,
    dir: &Path,
    targets: &[(&str, &[&str])],
) -> Result<BTreeMap<String, u64>, SymError> {
    if let Some(cached) = read_cache(dir, targets.len()) {
        return Ok(cached);
    }
    pdb::ensure_pdb(
        id,
        dir,
        &dll.file_name().unwrap_or_default().to_string_lossy(),
    )?;
    let rvas = symbols::resolve(dll, dir, targets)?;
    write_cache(dir, &rvas);
    Ok(rvas)
}

fn cache_file(dir: &Path) -> PathBuf {
    dir.join("tray-symbols.txt")
}

fn read_cache(dir: &Path, expected: usize) -> Option<BTreeMap<String, u64>> {
    let raw = std::fs::read_to_string(cache_file(dir)).ok()?;
    let mut rvas = BTreeMap::new();
    for line in raw.lines() {
        let (label, value) = line.split_once('=')?;
        rvas.insert(label.to_owned(), value.parse().ok()?);
    }
    (rvas.len() == expected).then_some(rvas)
}

fn write_cache(dir: &Path, rvas: &BTreeMap<String, u64>) {
    let body = rvas
        .iter()
        .map(|(label, rva)| format!("{label}={rva}"))
        .collect::<Vec<_>>()
        .join("\n");
    let _ = std::fs::write(cache_file(dir), format!("{body}\n"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> BTreeMap<String, u64> {
        SYSTEM_TRAY_TARGETS
            .iter()
            .enumerate()
            .map(|(index, (label, _))| ((*label).to_owned(), index as u64))
            .collect()
    }

    #[test]
    fn the_cache_round_trips_a_full_table() {
        let dir = std::env::temp_dir().join("nooksill-syms-round-trip");
        std::fs::create_dir_all(&dir).unwrap();
        let written = table();
        write_cache(&dir, &written);
        let read = read_cache(&dir, SYSTEM_TRAY_TARGETS.len()).expect("cache");
        assert_eq!(read, written);
        let _ = std::fs::remove_file(cache_file(&dir));
    }

    #[test]
    fn a_short_cache_is_ignored() {
        let dir = std::env::temp_dir().join("nooksill-syms-short");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(cache_file(&dir), "only-one=1\n").unwrap();
        assert!(read_cache(&dir, SYSTEM_TRAY_TARGETS.len()).is_none());
        let _ = std::fs::remove_file(cache_file(&dir));
    }

    #[test]
    fn the_module_list_covers_every_shared_label() {
        let total: usize = MODULES.iter().map(|(_, targets)| targets.len()).sum();
        assert_eq!(total, nooksill_core::tray_syms::LABELS.len());
    }
}
