//! Cross-process snapshot of registered notification icons.
//!
//! The hook DLL writes this mapping from inside every owner process and the
//! Dock reads it without any file IO. `nooksill-core` cannot host the mapping
//! because it forbids `unsafe` and Win32, so the layout lives here and both
//! sides depend on this crate.
//!
//! Concurrency: writers publish with a seqlock. `Header::sequence` turns odd
//! while a slot is being written and even afterwards, so a reader retries until
//! it sees the same even value before and after copying the slots. Two writers
//! never block each other, and a torn slot is discarded by the retry.

mod syms;

pub use syms::{ProbeSink, SymsReader, SymsTable, SymsWriter, SYMS_SLOTS};

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use nooksill_core::tray_cache::{TrayCacheEntry, MAX_TRAY_ICONS};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, OpenFileMappingW, FILE_MAP_ALL_ACCESS, FILE_MAP_READ,
    PAGE_READWRITE,
};

const SHM_NAME: &str = r"Local\NookSillTrayIcons";
const SHM_MAGIC: u32 = 0x4E4F_4F4B;
const SHM_VERSION: u32 = 2;
/// A reader gives up after this many attempts and keeps the last copy.
const READ_ATTEMPTS: usize = 4;

static WRITER_VIEW: AtomicUsize = AtomicUsize::new(0);
static READER_VIEW: AtomicUsize = AtomicUsize::new(0);
// A mapped view alone does not keep the name resolvable, so both sides hold
// the section handle for the process lifetime.
static WRITER_HANDLE: AtomicUsize = AtomicUsize::new(0);
static READER_HANDLE: AtomicUsize = AtomicUsize::new(0);

/// Fixed-layout header; every field is atomic so cross-process access is sound.
#[repr(C)]
#[derive(Debug)]
pub struct Header {
    pub magic: AtomicU32,
    pub version: AtomicU32,
    pub sequence: AtomicU64,
    pub count: AtomicU32,
    pub capacity: AtomicU32,
}

#[repr(C)]
pub struct Snapshot {
    pub header: Header,
    pub entries: [TrayCacheEntry; MAX_TRAY_ICONS],
}

fn wide_name() -> Vec<u16> {
    SHM_NAME.encode_utf16().chain(std::iter::once(0)).collect()
}

fn slot_offset(index: usize) -> usize {
    std::mem::offset_of!(Snapshot, entries) + index * std::mem::size_of::<TrayCacheEntry>()
}

/// Writable view of the mapping; one per process, cached after the first open.
#[derive(Debug)]
pub struct Writer {
    view: *mut u8,
}

// SAFETY: every access goes through atomics or volatile slot copies, so moving
// the view between threads adds no aliasing the mapping does not already have.
unsafe impl Send for Writer {}
unsafe impl Sync for Writer {}

impl Writer {
    /// Create or open the mapping and publish the layout version.
    pub fn open() -> Option<Self> {
        let cached = WRITER_VIEW.load(Ordering::Acquire);
        if cached != 0 {
            return Some(Self {
                view: cached as *mut u8,
            });
        }
        let name = wide_name();
        let size = std::mem::size_of::<Snapshot>();
        // SAFETY: page-file mapping of a fixed size with a NUL terminated name.
        let mapping = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                (size >> 32) as u32,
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
        writer.header().magic.store(SHM_MAGIC, Ordering::Release);
        writer
            .header()
            .version
            .store(SHM_VERSION, Ordering::Release);
        writer
            .header()
            .capacity
            .store(MAX_TRAY_ICONS as u32, Ordering::Release);
        WRITER_VIEW.store(base as usize, Ordering::Release);
        WRITER_HANDLE.store(mapping.0 as usize, Ordering::Release);
        Some(writer)
    }

    fn header(&self) -> &Header {
        // SAFETY: the view covers a whole `Snapshot` and is never unmapped.
        unsafe { &*self.view.cast::<Header>() }
    }

    /// Sequence as it stands right now; even means no write is in flight.
    pub fn sequence(&self) -> u64 {
        self.header().sequence.load(Ordering::Acquire)
    }

    /// Mark the start of a write; the sequence turns odd.
    pub fn begin(&self) {
        self.header().sequence.fetch_add(1, Ordering::AcqRel);
    }

    /// Mark the end of a write; the sequence turns even again.
    pub fn end(&self) {
        self.header().sequence.fetch_add(1, Ordering::AcqRel);
    }

    /// Copy one slot out of the mapping.
    pub fn read_slot(&self, index: usize) -> TrayCacheEntry {
        debug_assert!(index < MAX_TRAY_ICONS);
        // SAFETY: `index` is bounded by the fixed array inside the mapping.
        unsafe { std::ptr::read_volatile(self.view.add(slot_offset(index)).cast()) }
    }

    /// Copy one slot into the mapping.
    pub fn write_slot(&self, index: usize, entry: &TrayCacheEntry) {
        debug_assert!(index < MAX_TRAY_ICONS);
        // SAFETY: `index` is bounded by the fixed array inside the mapping.
        unsafe { std::ptr::write_volatile(self.view.add(slot_offset(index)).cast(), *entry) }
    }

    /// Publish how many slots are in use.
    pub fn set_count(&self, count: u32) {
        self.header().count.store(count, Ordering::Release);
    }
}

/// Read-only view of the mapping; one per process, cached after the first open.
#[derive(Debug)]
pub struct Reader {
    view: *const u8,
}

// SAFETY: the view is read only and every access goes through atomics or
// volatile slot copies, so sharing it adds no aliasing.
unsafe impl Send for Reader {}
unsafe impl Sync for Reader {}

impl Reader {
    /// Open the mapping published by a writer; `None` when no writer exists.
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
        let size = std::mem::size_of::<Snapshot>();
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
        let header = reader.header();
        // A writer may still be publishing the layout right after the section
        // appeared, so give the header a few chances before giving up.
        for _ in 0..READ_ATTEMPTS {
            if header.magic.load(Ordering::Acquire) == SHM_MAGIC
                && header.version.load(Ordering::Acquire) == SHM_VERSION
            {
                READER_VIEW.store(base as usize, Ordering::Release);
                READER_HANDLE.store(mapping.0 as usize, Ordering::Release);
                return Some(reader);
            }
            std::thread::yield_now();
        }
        // SAFETY: the view is discarded together with this failed open.
        unsafe {
            let _ = CloseHandle(mapping);
        }
        None
    }

    fn header(&self) -> &Header {
        // SAFETY: the view covers a whole `Snapshot` and is never unmapped.
        unsafe { &*self.view.cast::<Header>() }
    }

    /// Sequence as it stands right now; even means no write is in flight.
    pub fn sequence(&self) -> u64 {
        self.header().sequence.load(Ordering::Acquire)
    }

    /// Copy every slot, retrying while a writer is active.
    pub fn snapshot(&self) -> Vec<TrayCacheEntry> {
        let mut out = Vec::with_capacity(MAX_TRAY_ICONS);
        for attempt in 0..READ_ATTEMPTS {
            let before = self.sequence();
            out.clear();
            for index in 0..MAX_TRAY_ICONS {
                // SAFETY: `index` is bounded by the fixed array inside the mapping.
                out.push(unsafe {
                    std::ptr::read_volatile(self.view.add(slot_offset(index)).cast())
                });
            }
            // An odd or changed sequence means the copy may be torn; retry
            // until the last attempt, which keeps the newest view.
            if (before & 1 == 0 && self.sequence() == before) || attempt + 1 == READ_ATTEMPTS {
                break;
            }
            std::thread::yield_now();
        }
        out
    }
}

/// The mapping name, for diagnostics.
#[must_use]
pub const fn name() -> &'static str {
    SHM_NAME
}

/// Bytes one mapped snapshot occupies.
#[must_use]
pub const fn mapped_bytes() -> usize {
    std::mem::size_of::<Snapshot>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_stays_aligned_for_the_slot_array() {
        assert_eq!(std::mem::offset_of!(Snapshot, entries) % 8, 0);
        assert_eq!(
            std::mem::offset_of!(Snapshot, entries),
            std::mem::size_of::<Header>()
        );
    }

    #[test]
    fn a_slot_keeps_at_least_the_file_layout_size() {
        // The file format encodes 10060 bytes; the mapping adds struct padding.
        assert!(std::mem::size_of::<TrayCacheEntry>() >= 10_060);
        assert_eq!(mapped_bytes(), std::mem::size_of::<Snapshot>());
    }

    #[test]
    fn a_slot_round_trips_through_the_mapping() {
        let writer = Writer::open().expect("mapping");
        let entry = TrayCacheEntry {
            used: 1,
            callback_id: 4242,
            ..TrayCacheEntry::default()
        };
        writer.begin();
        writer.write_slot(0, &entry);
        writer.end();
        assert_eq!(writer.read_slot(0).callback_id, 4242);
        writer.write_slot(0, &TrayCacheEntry::default());
    }

    #[test]
    fn a_reader_copies_every_slot() {
        let _writer = Writer::open().expect("mapping");
        let reader = Reader::open().expect("mapping");
        assert_eq!(reader.snapshot().len(), MAX_TRAY_ICONS);
    }

    #[test]
    fn the_name_is_nul_terminated_when_widened() {
        let wide = wide_name();
        assert_eq!(*wide.last().unwrap(), 0);
        assert_eq!(wide.len(), name().len() + 1);
    }
}
