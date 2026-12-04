//! Interception of `Shell_NotifyIconW`, the only source of tray icon pixels.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use nooksill_core::tray_cache::{TrayCacheEntry, MAX_TRAY_ICONS, TRAY_ICON_SIZE};
use nooksill_shm::Writer;
use windows::core::{s, w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Memory::{VirtualProtect, PAGE_READWRITE};
use windows::Win32::System::ProcessStatus::EnumProcessModules;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::SystemServices::IMAGE_ORDINAL_FLAG64;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId};
use windows::Win32::UI::Shell::{
    NIF_GUID, NIF_ICON, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, IsWindow, PostMessageW, RegisterWindowMessageW, SendMessageTimeoutW, DI_IMAGE,
    HWND_BROADCAST, SMTO_ABORTIFHUNG,
};

use crate::tone;

type NotifyFn = unsafe extern "system" fn(u32, *const NOTIFYICONDATAW) -> BOOL;
type Pixels = [u8; TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4];

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static LAST_PATCH: AtomicU64 = AtomicU64::new(0);

/// Re-enumeration interval; module loads are rare, so once a second is enough.
const REPATCH_MS: u64 = 1000;
/// Same value as `worker::WM_APP_WAKE`; it only has to wake the Dock loop.
const WM_TRAY_CHANGED: u32 = 0x0801;

/// Identity of one registration inside the shared snapshot.
struct SlotKey {
    hwnd: u64,
    id: u32,
    guid: Option<[u8; 16]>,
    pid: u32,
}

/// Ask running apps to re-register icons that predate the injected hook.
pub fn nudge_registrations() {
    let name = windows::core::w!("TaskbarCreated");
    // SAFETY: `name` is NUL terminated; zero means the message is unavailable.
    let message = unsafe { RegisterWindowMessageW(PCWSTR(name.as_ptr())) };
    if message == 0 {
        return;
    }
    let mut result = 0_usize;
    // SAFETY: a broadcast with a timeout cannot hang on a hung window.
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            message,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            200,
            Some(&mut result),
        );
    }
}

/// Patch `Shell_NotifyIconW` imports in every currently loaded module.
pub fn install() {
    patch_loaded_modules();
    LAST_PATCH.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
}

/// Catch DLLs loaded after the first patch, rate-limited inside each process.
pub fn refresh_modules() {
    let now = unsafe { GetTickCount64() };
    let last = LAST_PATCH.load(Ordering::Relaxed);
    if now.wrapping_sub(last) < REPATCH_MS {
        return;
    }
    if LAST_PATCH
        .compare_exchange(last, now, Ordering::AcqRel, Ordering::Relaxed)
        .is_ok()
    {
        patch_loaded_modules();
    }
}

/// `EnumProcessModules` takes a byte count, not the `Vec` struct size.
fn module_buffer_len(capacity: usize) -> u32 {
    (capacity * std::mem::size_of::<HMODULE>()) as u32
}

fn patch_loaded_modules() {
    // SAFETY: shell32 is already loaded in every GUI process using tray icons.
    let Ok(shell) = (unsafe { GetModuleHandleW(w!("shell32.dll")) }) else {
        return;
    };
    // SAFETY: the exported function address is stable for the process lifetime.
    let Some(addr) = (unsafe { GetProcAddress(shell, s!("Shell_NotifyIconW")) }) else {
        return;
    };
    ORIGINAL.store(addr as usize, Ordering::Relaxed);

    let process = unsafe { GetCurrentProcess() };
    let mut needed = 0_u32;
    // SAFETY: a null buffer with size zero only asks for the required size.
    if unsafe { EnumProcessModules(process, std::ptr::null_mut(), 0, &raw mut needed) }.is_err()
        || needed == 0
    {
        return;
    }
    let capacity = (needed as usize / std::mem::size_of::<HMODULE>()).min(1024);
    let mut modules = vec![HMODULE::default(); capacity];
    // SAFETY: `modules` is writable and the byte count covers its capacity.
    if unsafe {
        EnumProcessModules(
            process,
            modules.as_mut_ptr(),
            module_buffer_len(capacity),
            &raw mut needed,
        )
    }
    .is_err()
    {
        return;
    }
    let count = (needed as usize / std::mem::size_of::<HMODULE>()).min(modules.len());
    for module in &modules[..count] {
        // SAFETY: `module.0` is a loaded PE image base in this process.
        unsafe { patch_module_imports(module.0 as *const u8) };
    }
}

/// Whether `len` bytes at `rva` stay inside the mapped image.
fn in_image(size: usize, rva: usize, len: usize) -> bool {
    rva.checked_add(len).is_some_and(|end| end <= size)
}

/// `SizeOfImage` from the optional header, or zero for a header that is not PE.
unsafe fn image_size(base: *const u8, limit: usize) -> usize {
    if limit < 0x40 || std::ptr::read_unaligned(base.cast::<u16>()) != 0x5A4D {
        return 0;
    }
    let lfanew = std::ptr::read_unaligned(base.add(0x3C).cast::<u32>()) as usize;
    if !in_image(limit, lfanew, 24 + 112 + 16) {
        return 0;
    }
    let nt = base.add(lfanew);
    if std::ptr::read_unaligned(nt.cast::<u32>()) != 0x0000_4550 {
        return 0;
    }
    let optional = nt.add(24);
    let magic = std::ptr::read_unaligned(optional.cast::<u16>());
    if magic != 0x20B && magic != 0x10B {
        return 0;
    }
    std::ptr::read_unaligned(optional.add(56).cast::<u32>()) as usize
}

/// Case-insensitive comparison against an ASCII name inside the image.
unsafe fn name_in_image(base: *const u8, size: usize, rva: usize, expected: &str) -> bool {
    if !in_image(size, rva, expected.len() + 1) {
        return false;
    }
    let start = base.add(rva);
    for (offset, expected_byte) in expected.bytes().enumerate() {
        let actual = std::ptr::read_unaligned(start.add(offset));
        if !actual.eq_ignore_ascii_case(&expected_byte) {
            return false;
        }
    }
    std::ptr::read_unaligned(start.add(expected.len())) == 0
}

unsafe fn patch_module_imports(base: *const u8) {
    // Every offset below is checked against `size`: this code runs inside
    // foreign processes, where one bad dereference crashes the host app.
    // The header itself is bounded by the caller, not by `SizeOfImage`.
    let size = image_size(base, 1 << 30);
    if size == 0 {
        return;
    }
    let lfanew = std::ptr::read_unaligned(base.add(0x3C).cast::<u32>()) as usize;
    let optional = base.add(lfanew).add(24);
    let magic = std::ptr::read_unaligned(optional.cast::<u16>());
    let directories = if magic == 0x20B {
        optional.add(112)
    } else {
        optional.add(96)
    };
    // Data directory index 1 is the import table; its RVA sits at +8.
    let import_rva = std::ptr::read_unaligned(directories.add(8).cast::<u32>()) as usize;
    if import_rva == 0 {
        return;
    }
    let mut descriptor_rva = import_rva;
    loop {
        if !in_image(size, descriptor_rva, 20) {
            return;
        }
        let descriptor = base.add(descriptor_rva);
        let original_thunk = std::ptr::read_unaligned(descriptor.cast::<u32>()) as usize;
        let name_rva = std::ptr::read_unaligned(descriptor.add(12).cast::<u32>()) as usize;
        let first_thunk = std::ptr::read_unaligned(descriptor.add(16).cast::<u32>()) as usize;
        if original_thunk == 0 && name_rva == 0 && first_thunk == 0 {
            return;
        }
        // A descriptor without a module name belongs to somebody else.
        if name_rva != 0
            && original_thunk != 0
            && first_thunk != 0
            && name_in_image(base, size, name_rva, "shell32.dll")
        {
            let mut i = 0_usize;
            loop {
                let lookup_rva = original_thunk.saturating_add(i * 8);
                if !in_image(size, lookup_rva, 8) {
                    break;
                }
                let thunk = std::ptr::read_unaligned(base.add(lookup_rva).cast::<u64>());
                if thunk == 0 {
                    break;
                }
                let target_rva = first_thunk.saturating_add(i * 8);
                let hint_name = (thunk as usize).saturating_add(2);
                if thunk & IMAGE_ORDINAL_FLAG64 == 0
                    && in_image(size, target_rva, 8)
                    && name_in_image(base, size, hint_name, "Shell_NotifyIconW")
                {
                    patch_thunk(base.add(target_rva).cast::<u64>().cast_mut());
                }
                i += 1;
            }
        }
        descriptor_rva = descriptor_rva.saturating_add(20);
    }
}

unsafe fn patch_thunk(target: *mut u64) {
    let page = (target as usize) & !0xFFF;
    let mut old = PAGE_READWRITE;
    // SAFETY: `page` covers `target` and the original protection is restored.
    if unsafe { VirtualProtect(page as *const c_void, 0x1000, PAGE_READWRITE, &raw mut old) }
        .is_ok()
    {
        std::ptr::write_unaligned(target, (hooked_notify as *const c_void) as u64);
        let _ = unsafe { VirtualProtect(page as *const c_void, 0x1000, old, &raw mut old) };
    }
}

unsafe extern "system" fn hooked_notify(message: u32, data: *const NOTIFYICONDATAW) -> BOOL {
    let original = ORIGINAL.load(Ordering::Relaxed);
    if original == 0 {
        return BOOL(0);
    }
    // SAFETY: the address is the unmodified Shell_NotifyIconW export.
    let call: NotifyFn = unsafe { std::mem::transmute(original) };
    let result = unsafe { call(message, data) };
    if result.as_bool() && !data.is_null() {
        // SAFETY: the caller passes a valid NOTIFYICONDATAW for this call.
        commit(message, unsafe { &*data });
    }
    result
}

/// Publish one registration into the shared mapping; no file IO and no lock.
fn commit(message: u32, data: &NOTIFYICONDATAW) {
    if message != NIM_ADD.0 && message != NIM_MODIFY.0 && message != NIM_DELETE.0 {
        return;
    }
    let pixels = capture(message, data);
    let Some(writer) = Writer::open() else {
        return;
    };
    let key = cache_key(data, unsafe { GetCurrentProcessId() });
    let slots = read_slots(&writer);
    let Some(slot) = find_slot(&slots, &key, message != NIM_DELETE.0) else {
        return;
    };
    let before = slots[slot];
    let sequence = writer.sequence();
    writer.begin();
    if message == NIM_DELETE.0 {
        writer.write_slot(slot, &TrayCacheEntry::default());
    } else {
        let mut entry = before;
        let stamp = next_stamp(&before, sequence);
        if !update(&mut entry, data, pixels, stamp) {
            // Nothing changed, so the readers have nothing to re-read.
            writer.end();
            return;
        }
        writer.write_slot(slot, &entry);
    }
    writer.set_count(used_after(&slots, slot, message));
    writer.end();
    let dock = tone::dock_window();
    if dock != 0 {
        // SAFETY: a destroyed hwnd only makes PostMessageW fail.
        unsafe {
            let hwnd = HWND(dock as *mut c_void);
            let _ = PostMessageW(Some(hwnd), WM_TRAY_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

fn read_slots(writer: &Writer) -> Vec<TrayCacheEntry> {
    (0..MAX_TRAY_ICONS)
        .map(|index| writer.read_slot(index))
        .collect()
}

/// Used slots after this write; dead slots still count until they are reused.
fn used_after(slots: &[TrayCacheEntry], slot: usize, message: u32) -> u32 {
    let used = slots.iter().filter(|entry| entry.used != 0).count() as u32;
    if message == NIM_DELETE.0 {
        used.saturating_sub(1)
    } else if slots[slot].used == 0 {
        used + 1
    } else {
        used
    }
}

/// Rasterize the icon before taking the lock; it is the slowest part of a write.
fn capture(message: u32, data: &NOTIFYICONDATAW) -> Option<Pixels> {
    if message == NIM_DELETE.0 || data.uFlags.0 & NIF_ICON.0 == 0 || data.hIcon.0.is_null() {
        return None;
    }
    icon_pixels(data.hIcon)
}

/// Fill the slot and report whether anything actually changed.
fn update(
    entry: &mut TrayCacheEntry,
    data: &NOTIFYICONDATAW,
    pixels: Option<Pixels>,
    stamp: u64,
) -> bool {
    let before = *entry;
    fill(entry, data, pixels, stamp);
    *entry != before
}

fn fill(entry: &mut TrayCacheEntry, data: &NOTIFYICONDATAW, pixels: Option<Pixels>, stamp: u64) {
    let guid = guid_bytes(&data.guidItem);
    entry.used = 1;
    entry.pid = unsafe { GetCurrentProcessId() };
    entry.owner_hwnd = data.hWnd.0 as u64;
    // The tray callback carries `uID` in wParam even for GUID registrations.
    entry.callback_id = data.uID;
    entry.callback_message = data.uCallbackMessage;
    entry.flags = data.uFlags.0;
    entry.guid = guid;
    if data.uFlags.0 & NIF_TIP.0 != 0 {
        entry.label_len = data
            .szTip
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(data.szTip.len()) as u32;
        entry.label = data.szTip;
    }
    let mut exe = [0_u16; 260];
    // SAFETY: `exe` is a writable UTF-16 buffer of 260 units.
    let len = unsafe { GetModuleFileNameW(None, &mut exe) } as usize;
    entry.exe_len = len.min(exe.len()) as u32;
    entry.exe = exe;
    if let Some(bitmap) = pixels {
        entry.width = TRAY_ICON_SIZE as u32;
        entry.height = TRAY_ICON_SIZE as u32;
        entry.rgba = bitmap;
    }
    entry.stamp = stamp;
}

/// Keep the first-registration stamp so icon updates do not reorder the panel.
fn next_stamp(entry: &TrayCacheEntry, sequence: u64) -> u64 {
    if entry.used != 0 && entry.stamp != 0 {
        entry.stamp
    } else {
        sequence.wrapping_add(1)
    }
}

fn find_slot(entries: &[TrayCacheEntry], key: &SlotKey, allow_new: bool) -> Option<usize> {
    if let Some(slot) = entries.iter().position(|entry| same(entry, key)) {
        return Some(slot);
    }
    if let Some(slot) = entries.iter().position(|entry| entry.used == 0) {
        return Some(slot);
    }
    if !allow_new {
        return None;
    }
    // A crashed owner never sends NIM_DELETE; reclaim its slot before the
    // snapshot fills up and new registrations start to disappear.
    entries.iter().position(owner_gone)
}

fn same(entry: &TrayCacheEntry, key: &SlotKey) -> bool {
    if entry.used == 0 || entry.owner_hwnd != key.hwnd {
        return false;
    }
    // A recycled hwnd or id from another process must not inherit this slot.
    if entry.pid != 0 && entry.pid != key.pid {
        return false;
    }
    // A GUID registration is identified by its GUID; `uID` only drives the
    // callback message and may be reused across GUIDs.
    match key.guid {
        Some(guid) => entry.guid == guid,
        None => entry.callback_id == key.id,
    }
}

/// `IsWindow` is process independent, so a destroyed owner is visible here.
fn owner_gone(entry: &TrayCacheEntry) -> bool {
    entry.owner_hwnd == 0
        || !unsafe { IsWindow(Some(HWND(entry.owner_hwnd as *mut c_void))) }.as_bool()
}

fn cache_key(data: &NOTIFYICONDATAW, pid: u32) -> SlotKey {
    SlotKey {
        hwnd: data.hWnd.0 as u64,
        id: data.uID,
        guid: (data.uFlags.0 & NIF_GUID.0 != 0).then(|| guid_bytes(&data.guidItem)),
        pid,
    }
}

fn guid_bytes(data: &windows_core::GUID) -> [u8; 16] {
    let mut out = [0_u8; 16];
    out[0..4].copy_from_slice(&data.data1.to_le_bytes());
    out[4..6].copy_from_slice(&data.data2.to_le_bytes());
    out[6..8].copy_from_slice(&data.data3.to_le_bytes());
    out[8..16].copy_from_slice(&data.data4);
    out
}

fn icon_pixels(
    icon: windows::Win32::UI::WindowsAndMessaging::HICON,
) -> Option<[u8; TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4]> {
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = TRAY_ICON_SIZE as i32;
    info.bmiHeader.biHeight = -(TRAY_ICON_SIZE as i32);
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = 0;
    let mut bits = std::ptr::null_mut();
    // SAFETY: all parameters are initialized and `bits` receives the DIB base.
    let dib = unsafe {
        CreateDIBSection(
            None,
            &raw const info,
            DIB_RGB_COLORS,
            &raw mut bits,
            None,
            0,
        )
    }
    .ok()?;
    if bits.is_null() {
        return None;
    }
    // SAFETY: use a desktop DC only for the lifetime of this call.
    let screen = unsafe { GetDC(None) };
    let dc = unsafe { CreateCompatibleDC(Some(screen)) };
    let old = unsafe { SelectObject(dc, HGDIOBJ(dib.0)) };
    // SAFETY: the DIB is 48x48x32bpp and the icon handle came from this call.
    let drawn = unsafe {
        DrawIconEx(
            dc,
            0,
            0,
            icon,
            TRAY_ICON_SIZE as i32,
            TRAY_ICON_SIZE as i32,
            0,
            None,
            DI_IMAGE,
        )
    };
    let mut out = [0_u8; TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4];
    if drawn.is_ok() {
        // SAFETY: the DIB owns `48*48*4` initialized bytes.
        let bgra = unsafe { std::slice::from_raw_parts(bits.cast::<u8>(), out.len()) };
        for (dst, src) in out
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(bgra.as_chunks::<4>().0)
        {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = src[3];
        }
    }
    // SAFETY: restore and release every GDI object created above.
    unsafe {
        let _ = SelectObject(dc, old);
        let _ = DeleteDC(dc);
        let _ = ReleaseDC(None, screen);
        let _ = DeleteObject(HGDIOBJ(dib.0));
    }
    drawn.is_ok().then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(hwnd: u64, id: u32, pid: u32) -> SlotKey {
        SlotKey {
            hwnd,
            id,
            guid: None,
            pid,
        }
    }

    fn dead_entry() -> TrayCacheEntry {
        TrayCacheEntry {
            used: 1,
            pid: 7,
            owner_hwnd: 0,
            callback_id: 1,
            ..TrayCacheEntry::default()
        }
    }

    #[test]
    fn module_buffer_uses_element_size() {
        assert_eq!(
            module_buffer_len(88),
            88 * std::mem::size_of::<HMODULE>() as u32
        );
    }

    #[test]
    fn icon_updates_keep_the_first_stamp() {
        let existing = TrayCacheEntry {
            used: 1,
            stamp: 7,
            ..TrayCacheEntry::default()
        };
        assert_eq!(next_stamp(&existing, 99), 7);
        assert_eq!(next_stamp(&TrayCacheEntry::default(), 99), 100);
    }

    #[test]
    fn offsets_beyond_the_image_are_rejected() {
        assert!(in_image(0x1000, 0xFF8, 8));
        assert!(!in_image(0x1000, 0xFF8, 16));
        assert!(!in_image(0x1000, usize::MAX, 8));
    }

    #[test]
    fn a_header_outside_the_image_yields_no_size() {
        let mut bytes = vec![0_u8; 0x100];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3C..0x40].copy_from_slice(&0x8000_u32.to_le_bytes());
        // SAFETY: the buffer is a live allocation of 0x100 bytes.
        assert_eq!(unsafe { image_size(bytes.as_ptr(), bytes.len()) }, 0);
    }

    #[test]
    fn a_name_outside_the_image_never_matches() {
        let mut bytes = [0_u8; 0x40];
        bytes[..17].copy_from_slice(b"Shell_NotifyIconW");
        // SAFETY: the buffer is a live allocation of 0x40 bytes.
        assert!(unsafe { name_in_image(bytes.as_ptr(), 0x40, 0, "Shell_NotifyIconW") });
        assert!(!unsafe { name_in_image(bytes.as_ptr(), 0x10, 0, "Shell_NotifyIconW") });
    }

    #[test]
    fn another_process_never_inherits_a_slot() {
        let entry = TrayCacheEntry {
            used: 1,
            pid: 7,
            owner_hwnd: 42,
            callback_id: 3,
            ..TrayCacheEntry::default()
        };
        assert!(same(&entry, &key(42, 3, 7)));
        assert!(!same(&entry, &key(42, 3, 8)));
        assert!(!same(&entry, &key(42, 4, 7)));
    }

    #[test]
    fn a_guid_registration_only_matches_its_own_guid() {
        let entry = TrayCacheEntry {
            used: 1,
            pid: 7,
            owner_hwnd: 42,
            callback_id: 3,
            guid: [1; 16],
            ..TrayCacheEntry::default()
        };
        let mut mine = key(42, 3, 7);
        mine.guid = Some([1; 16]);
        let mut other = key(42, 3, 7);
        other.guid = Some([2; 16]);
        assert!(same(&entry, &mine));
        assert!(!same(&entry, &other));
    }

    #[test]
    fn an_unused_slot_is_taken_before_a_dead_one() {
        let slots = vec![TrayCacheEntry::default()];
        assert_eq!(find_slot(&slots, &key(42, 3, 7), true), Some(0));
    }

    #[test]
    fn a_full_snapshot_reclaims_a_dead_owner() {
        let slots = vec![dead_entry(); MAX_TRAY_ICONS];
        assert_eq!(find_slot(&slots, &key(42, 3, 7), true), Some(0));
    }

    #[test]
    fn a_delete_never_reclaims_another_slot() {
        let slots = vec![dead_entry(); MAX_TRAY_ICONS];
        assert_eq!(find_slot(&slots, &key(42, 3, 7), false), None);
    }

    #[test]
    fn the_used_count_follows_the_write() {
        let full = vec![dead_entry(); MAX_TRAY_ICONS];
        assert_eq!(used_after(&full, 0, NIM_MODIFY.0), MAX_TRAY_ICONS as u32);
        assert_eq!(
            used_after(&full, 0, NIM_DELETE.0),
            MAX_TRAY_ICONS as u32 - 1
        );
        let mut with_gap = full.clone();
        with_gap[0].used = 0;
        assert_eq!(used_after(&with_gap, 0, NIM_ADD.0), MAX_TRAY_ICONS as u32);
    }

    #[test]
    fn a_repeated_registration_changes_nothing() {
        let data = NOTIFYICONDATAW {
            uID: 5,
            ..Default::default()
        };
        let mut entry = TrayCacheEntry::default();
        assert!(update(&mut entry, &data, None, 1));
        assert!(!update(&mut entry, &data, None, 1));
    }

    #[test]
    fn a_changed_tip_counts_as_a_change() {
        let mut entry = TrayCacheEntry::default();
        let mut data = NOTIFYICONDATAW {
            uID: 5,
            uFlags: NIF_TIP,
            ..Default::default()
        };
        assert!(update(&mut entry, &data, None, 1));
        data.szTip[0] = u16::from(b'x');
        assert!(update(&mut entry, &data, None, 1));
    }

    #[test]
    fn the_callback_id_is_the_registration_uid() {
        let data = NOTIFYICONDATAW {
            uID: 77,
            uFlags: NIF_GUID,
            ..Default::default()
        };
        let mut entry = TrayCacheEntry::default();
        update(&mut entry, &data, None, 1);
        assert_eq!(entry.callback_id, 77);
    }
}
