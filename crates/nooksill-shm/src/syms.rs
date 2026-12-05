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
    FILE_MAP_WRITE, PAGE_READWRITE,
};

// The layout version is part of the name: a stale mapping left by an older
// Dock has a different size, and mapping a larger view over it faults.
const SYMS_NAME: &str = r"Local\NookSillTraySyms4";
const SYMS_MAGIC: u32 = 0x4E4F_5359;
const SYMS_VERSION: u32 = 1;
/// Room for every known label plus later additions.
pub const SYMS_SLOTS: usize = 32;

static WRITER_VIEW: AtomicUsize = AtomicUsize::new(0);
static READER_VIEW: AtomicUsize = AtomicUsize::new(0);
static SINK_VIEW: AtomicUsize = AtomicUsize::new(0);

/// Fixed layout; every field is atomic so cross-process access is sound.
#[repr(C)]
#[derive(Debug)]
pub struct SymsTable {
    pub magic: AtomicU32,
    pub version: AtomicU32,
    pub count: AtomicU32,
    pub probe_state: AtomicU32,
    pub rvas: [AtomicU64; SYMS_SLOTS],
    // Read-only probe telemetry written by the injected copy in explorer.exe.
    pub show_calls: AtomicU32,
    pub measure_calls: AtomicU32,
    pub show_self: AtomicU64,
    pub measure_self: AtomicU64,
    // Entry diagnostics: how often the message hook ran and where the tray
    // module sits, so a probe that never installs can be explained.
    pub hook_calls: AtomicU32,
    pub explorer_seen: AtomicU32,
    pub tray_module: AtomicU64,
    /// `Application::Current()` inside the shell, or zero.
    pub app_current: AtomicU64,
    /// Results of reflecting `SystemTray` XAML types inside the shell.
    pub xaml_type_ptr: AtomicU64,
    pub xaml_member_ptr: AtomicU64,
    pub xaml_status: AtomicU32,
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

    /// Count one entry of the diagnostic counter from the Dock side.
    pub fn bump_hook_calls(&self) {
        self.table().hook_calls.fetch_add(1, Ordering::AcqRel);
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

    /// Probe state: 0 not tried, 1 installed, 2 refused.
    #[must_use]
    pub fn probe_state(&self) -> u32 {
        self.table().probe_state.load(Ordering::Acquire)
    }

    /// How often the overflow flyout was shown.
    #[must_use]
    pub fn show_calls(&self) -> u32 {
        self.table().show_calls.load(Ordering::Acquire)
    }

    /// How often the overflow flyout was measured.
    #[must_use]
    pub fn measure_calls(&self) -> u32 {
        self.table().measure_calls.load(Ordering::Acquire)
    }

    /// `this` pointer of the last `Show` call, or zero.
    #[must_use]
    pub fn show_self(&self) -> u64 {
        self.table().show_self.load(Ordering::Acquire)
    }

    /// `this` pointer of the last `Measure` call, or zero.
    #[must_use]
    pub fn measure_self(&self) -> u64 {
        self.table().measure_self.load(Ordering::Acquire)
    }

    /// How often the message hook ran in the process that owns the probe.
    #[must_use]
    pub fn hook_calls(&self) -> u32 {
        self.table().hook_calls.load(Ordering::Acquire)
    }

    /// Nonzero once a process identified itself as explorer.
    #[must_use]
    pub fn explorer_seen(&self) -> u32 {
        self.table().explorer_seen.load(Ordering::Acquire)
    }

    /// Base of `SystemTray.dll` in that process, or zero when it is not loaded.
    #[must_use]
    pub fn tray_module(&self) -> u64 {
        self.table().tray_module.load(Ordering::Acquire)
    }

    /// `Application::Current()` in that process, or zero when there is none.
    #[must_use]
    pub fn app_current(&self) -> u64 {
        self.table().app_current.load(Ordering::Acquire)
    }

    /// `IXamlType` for `SystemTray.IconViewModel`, or zero.
    #[must_use]
    pub fn xaml_type_ptr(&self) -> u64 {
        self.table().xaml_type_ptr.load(Ordering::Acquire)
    }

    /// `IXamlMember` for its `Configuration` property, or zero.
    #[must_use]
    pub fn xaml_member_ptr(&self) -> u64 {
        self.table().xaml_member_ptr.load(Ordering::Acquire)
    }

    /// Packed HRESULTs of the two reflection calls.
    #[must_use]
    pub fn xaml_status(&self) -> u32 {
        self.table().xaml_status.load(Ordering::Acquire)
    }
}

/// Write side of the probe telemetry, used by the injected copy.
#[derive(Debug)]
pub struct ProbeSink {
    view: *mut u8,
}

// SAFETY: every field is atomic and the view is never unmapped.
unsafe impl Send for ProbeSink {}
unsafe impl Sync for ProbeSink {}

impl ProbeSink {
    /// Open a writable view of the mapping the Dock published.
    ///
    /// The reader view is read only; reusing its pointer would fault on the
    /// first store, so the sink opens its own `FILE_MAP_WRITE` view.
    pub fn open() -> Option<Self> {
        let cached = SINK_VIEW.load(Ordering::Acquire);
        if cached != 0 {
            return Some(Self {
                view: cached as *mut u8,
            });
        }
        let name = wide_name();
        // SAFETY: the name is NUL terminated and the section was created
        // writable by the Dock.
        let mapping =
            unsafe { OpenFileMappingW(FILE_MAP_WRITE.0, false, PCWSTR(name.as_ptr())) }.ok()?;
        let size = std::mem::size_of::<SymsTable>();
        // SAFETY: the section is `size` bytes long and writable here.
        let view = unsafe { MapViewOfFile(mapping, FILE_MAP_WRITE, 0, 0, size) };
        if view.Value.is_null() {
            // SAFETY: nothing references the section after this point.
            unsafe {
                let _ = CloseHandle(mapping);
            }
            return None;
        }
        let base = view.Value.cast::<u8>();
        let sink = Self { view: base };
        if sink.table().magic.load(Ordering::Acquire) != SYMS_MAGIC {
            // SAFETY: the view is discarded together with this failed open.
            unsafe {
                let _ = CloseHandle(mapping);
            }
            return None;
        }
        SINK_VIEW.store(base as usize, Ordering::Release);
        Some(sink)
    }

    fn table(&self) -> &SymsTable {
        // SAFETY: the view covers a whole `SymsTable` and is never unmapped.
        unsafe { &*self.view.cast::<SymsTable>() }
    }

    /// Record the outcome of a probe install attempt.
    pub fn set_state(&self, state: u32) {
        self.table().probe_state.store(state, Ordering::Release);
    }

    /// Record one `Show` call and its `this` pointer.
    pub fn record_show(&self, this: u64) {
        let table = self.table();
        table.show_self.store(this, Ordering::Release);
        table.show_calls.fetch_add(1, Ordering::AcqRel);
    }

    /// Record one `Measure` call and its `this` pointer.
    pub fn record_measure(&self, this: u64) {
        let table = self.table();
        table.measure_self.store(this, Ordering::Release);
        table.measure_calls.fetch_add(1, Ordering::AcqRel);
    }

    /// Count one message-hook entry.
    pub fn record_hook_call(&self) {
        self.table().hook_calls.fetch_add(1, Ordering::AcqRel);
    }

    /// Record that a process identified itself as explorer.
    pub fn record_explorer(&self) {
        self.table().explorer_seen.store(1, Ordering::Release);
    }

    /// Record the tray module base, or zero when it is not loaded.
    pub fn set_tray_module(&self, base: u64) {
        self.table().tray_module.store(base, Ordering::Release);
    }

    /// Record the `Application::Current()` pointer the shell reported.
    pub fn set_app_current(&self, value: u64) {
        self.table().app_current.store(value, Ordering::Release);
    }

    /// Record XAML type reflection: `(type, member, get_type_hr, get_member_hr)`.
    pub fn set_xaml_reflection(&self, xaml_type: u64, member: u64, type_hr: i32, member_hr: i32) {
        let table = self.table();
        table.xaml_type_ptr.store(xaml_type, Ordering::Release);
        table.xaml_member_ptr.store(member, Ordering::Release);
        let packed = ((type_hr as u32) << 16) | (member_hr as u32 & 0xFFFF);
        table.xaml_status.store(packed, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nooksill_core::tray_syms::LABELS;

    #[test]
    fn the_table_holds_every_label_with_room_to_spare() {
        assert!(SYMS_SLOTS >= LABELS.len());
        assert_eq!(std::mem::size_of::<SymsTable>(), 16 + SYMS_SLOTS * 8 + 72);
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
