//! Shared RVA table for the internal `SystemTray.dll` symbols.
//!
//! The Dock resolves the symbols with `nooksill-tray-syms` and publishes the
//! RVAs here; the injected copies read them without linking DbgHelp or WinHTTP.
//! Slot order comes from `nooksill_core::tray_syms::LABELS`.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, OpenFileMappingW, FILE_MAP_ALL_ACCESS, FILE_MAP_READ,
    PAGE_READWRITE,
};

const SYMS_NAME: &str = r"Local\NookSillTraySyms";
const SYMS_MAGIC: u32 = 0x4E4F_5359;
const SYMS_VERSION: u32 = 1;
/// Room for the ten known labels plus later additions.
pub const SYMS_SLOTS: usize = 16;

static WRITER_VIEW: AtomicUsize = AtomicUsize::new(0);
static READER_VIEW: AtomicUsize = AtomicUsize::new(0);

/// Fixed layout; every field is atomic so cross-process access is sound.
#[repr(C)]
#[derive(Debug)]
pub struct SymsTable {
    pub magic: AtomicU32,
    pub version: AtomicU32,
    pub count: AtomicU32,
    pub reserved: AtomicU32,
    pub rvas: [AtomicU64; SYMS_SLOTS],
}

fn wide_name() -> Vec<u16> {
    SYMS_NAME.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Writable view of the symbol table.
#[derive(Debug)]
pub struct SymsWriter {
    view: *mut u8,
}

// SAFETY: every field is atomic and the view is never unmapped.
unsafe impl Send for SymsWriter {}
unsafe impl Sync for SymsWriter {}

impl SymsWriter {
    /// Create or open the mapping.
    pub fn open() -> Option<Self> {
        let cached = WRITER_VIEW.load(Ordering::Acquire);
        if cached != 0 {
            return Some(Self {
                view: cached as *mut u8,
            });
        }
        let name = wide_name();
        let size = std::mem::size_of::<SymsTable>();
        // SAFETY: page-file mapping of a fixed size with a NUL terminated name.
        let mapping = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                size as u32,
                PCWSTR(name.as_ptr()),
            )
        }
        .ok()?;
        // SAFETY: the mapping is `size` bytes long and this process writes it.
        let view = unsafe { MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, size) };
        if view.Value.is_null() {
            // SAFETY: nothing references the section after this point.
            unsafe {
                let _ = CloseHandle(mapping);
            }
            return None;
        }
        let base = view.Value.cast::<u8>();
        let writer = Self { view: base };
        writer.table().magic.store(SYMS_MAGIC, Ordering::Release);
        writer
            .table()
            .version
            .store(SYMS_VERSION, Ordering::Release);
        WRITER_VIEW.store(base as usize, Ordering::Release);
        Some(writer)
    }

    fn table(&self) -> &SymsTable {
        // SAFETY: the view covers a whole `SymsTable` and is never unmapped.
        unsafe { &*self.view.cast::<SymsTable>() }
    }

    /// Publish RVAs in `LABELS` order; missing entries stay zero.
    pub fn publish(&self, rvas: &[u64]) {
        let table = self.table();
        for (index, slot) in table.rvas.iter().enumerate() {
            slot.store(rvas.get(index).copied().unwrap_or(0), Ordering::Release);
        }
        table
            .count
            .store(rvas.len().min(SYMS_SLOTS) as u32, Ordering::Release);
    }
}

/// Read-only view of the symbol table.
#[derive(Debug)]
pub struct SymsReader {
    view: *const u8,
}

// SAFETY: the view is read only and every field is atomic.
unsafe impl Send for SymsReader {}
unsafe impl Sync for SymsReader {}

impl SymsReader {
    /// Open the mapping published by the Dock; `None` when it is absent.
    pub fn open() -> Option<Self> {
        let cached = READER_VIEW.load(Ordering::Acquire);
        if cached != 0 {
            return Some(Self {
                view: cached as *const u8,
            });
        }
        let name = wide_name();
        // SAFETY: the name is NUL terminated and the section is opened read only.
        let mapping =
            unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, PCWSTR(name.as_ptr())) }.ok()?;
        let size = std::mem::size_of::<SymsTable>();
        // SAFETY: the section is `size` bytes long and only read here.
        let view = unsafe { MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, size) };
        if view.Value.is_null() {
            // SAFETY: nothing references the section after this point.
            unsafe {
                let _ = CloseHandle(mapping);
            }
            return None;
        }
        let base = view.Value.cast::<u8>();
        let reader = Self { view: base };
        if reader.table().magic.load(Ordering::Acquire) != SYMS_MAGIC {
            // SAFETY: the view is discarded together with this failed open.
            unsafe {
                let _ = CloseHandle(mapping);
            }
            return None;
        }
        READER_VIEW.store(base as usize, Ordering::Release);
        Some(reader)
    }

    fn table(&self) -> &SymsTable {
        // SAFETY: the view covers a whole `SymsTable` and is never unmapped.
        unsafe { &*self.view.cast::<SymsTable>() }
    }

    /// RVA published for one `LABELS` entry.
    #[must_use]
    pub fn rva(&self, index: usize) -> Option<u64> {
        let value = self.table().rvas.get(index)?.load(Ordering::Acquire);
        (value != 0).then_some(value)
    }

    /// How many slots the Dock published.
    #[must_use]
    pub fn count(&self) -> usize {
        self.table().count.load(Ordering::Acquire) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nooksill_core::tray_syms::LABELS;

    #[test]
    fn the_table_holds_every_label_with_room_to_spare() {
        assert!(SYMS_SLOTS >= LABELS.len());
        assert_eq!(std::mem::size_of::<SymsTable>(), 16 + SYMS_SLOTS * 8);
    }

    #[test]
    fn published_rvas_read_back_in_label_order() {
        let writer = SymsWriter::open().expect("mapping");
        let rvas: Vec<u64> = (1..=LABELS.len() as u64).collect();
        writer.publish(&rvas);
        let reader = SymsReader::open().expect("mapping");
        assert_eq!(reader.count(), LABELS.len());
        assert_eq!(reader.rva(0), Some(1));
        assert_eq!(reader.rva(LABELS.len() - 1), Some(LABELS.len() as u64));
        assert_eq!(reader.rva(LABELS.len()), None);
        writer.publish(&[]);
    }
}
