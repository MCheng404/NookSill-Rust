//! Interception of `Shell_NotifyIconW`, the only source of tray icon pixels.

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, AtomicU64, AtomicUsize, Ordering};

use nooksill_core::tray_cache::{
    TrayCache, TrayCacheEntry, MAX_TRAY_ICONS, TRAY_CACHE_MUTEX, TRAY_ICON_SIZE,
};
use windows::core::{s, w, BOOL, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Memory::{VirtualProtect, PAGE_READWRITE};
use windows::Win32::System::ProcessStatus::EnumProcessModules;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::SystemServices::IMAGE_ORDINAL_FLAG64;
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, GetCurrentProcessId, ReleaseMutex, WaitForSingleObject,
    INFINITE,
};
use windows::Win32::UI::Shell::{
    NIF_GUID, NIF_ICON, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, PostMessageW, RegisterWindowMessageW, SendMessageTimeoutW, DI_IMAGE,
    HWND_BROADCAST, SMTO_ABORTIFHUNG,
};

type NotifyFn = unsafe extern "system" fn(u32, *const NOTIFYICONDATAW) -> BOOL;

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static DOCK: AtomicIsize = AtomicIsize::new(0);
static LAST_PATCH: AtomicU64 = AtomicU64::new(0);

/// Re-enumeration interval; module loads are rare, so once a second is enough.
const REPATCH_MS: u64 = 1000;

/// Owns the cross-process cache mutex until the end of the write scope.
struct CacheLock(HANDLE);

impl CacheLock {
    fn acquire(name: &[u16]) -> Option<Self> {
        // SAFETY: `name` is NUL terminated and lives through the call.
        let mutex = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }.ok()?;
        // SAFETY: the handle stays valid until `Drop`.
        unsafe {
            let _ = WaitForSingleObject(mutex, INFINITE);
        }
        Some(Self(mutex))
    }
}

impl Drop for CacheLock {
    fn drop(&mut self) {
        // SAFETY: the handle was acquired in `acquire` and closed once here.
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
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

/// Remember where change notifications should be posted.
pub fn set_dock(raw_hwnd: isize) {
    DOCK.store(raw_hwnd, Ordering::Relaxed);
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

unsafe fn patch_module_imports(base: *const u8) {
    let dos = base as *const u16;
    if *dos != 0x5A4D {
        return;
    }
    let lfanew = std::ptr::read_unaligned(base.add(0x3C).cast::<u32>()) as usize;
    let nt = base.add(lfanew);
    if std::ptr::read_unaligned(nt.cast::<u32>()) != 0x0000_4550 {
        return;
    }
    let optional = nt.add(24);
    let magic = std::ptr::read_unaligned(optional.cast::<u16>());
    let directories = if magic == 0x20B {
        optional.add(112)
    } else {
        optional.add(96)
    };
    let import_rva = std::ptr::read_unaligned(directories.add(8).cast::<u32>());
    if import_rva == 0 {
        return;
    }
    let mut descriptor = base.add(import_rva as usize);
    loop {
        let original_thunk = std::ptr::read_unaligned(descriptor.cast::<u32>());
        let name_rva = std::ptr::read_unaligned(descriptor.add(12).cast::<u32>());
        let first_thunk = std::ptr::read_unaligned(descriptor.add(16).cast::<u32>());
        if original_thunk == 0 && name_rva == 0 && first_thunk == 0 {
            return;
        }
        if (name_rva == 0 || name_is(base.add(name_rva as usize), "shell32.dll"))
            && original_thunk != 0
            && first_thunk != 0
        {
            let lookup = base.add(original_thunk as usize).cast::<u64>();
            let iat = base.add(first_thunk as usize).cast::<u64>() as *mut u64;
            let mut i = 0;
            loop {
                let thunk = std::ptr::read_unaligned(lookup.add(i));
                if thunk == 0 {
                    break;
                }
                if thunk & IMAGE_ORDINAL_FLAG64 == 0 {
                    let hint_name = base.add(thunk as usize).add(2);
                    if name_is(hint_name, "Shell_NotifyIconW") {
                        let target = iat.add(i).cast::<u64>();
                        let replacement = (hooked_notify as *const c_void) as u64;
                        let page = (target as usize) & !0xFFF;
                        let mut old = PAGE_READWRITE;
                        if VirtualProtect(
                            page as *const c_void,
                            0x1000,
                            PAGE_READWRITE,
                            &raw mut old,
                        )
                        .is_ok()
                        {
                            std::ptr::write_unaligned(target, replacement);
                            let _ =
                                VirtualProtect(page as *const c_void, 0x1000, old, &raw mut old);
                        }
                    }
                }
                i += 1;
            }
        }
        descriptor = descriptor.add(20);
    }
}

unsafe fn name_is(ptr: *const u8, expected: &str) -> bool {
    let mut p = ptr;
    for expected_byte in expected.bytes() {
        let actual = std::ptr::read_unaligned(p);
        if !actual.eq_ignore_ascii_case(&expected_byte) {
            return false;
        }
        p = p.add(1);
    }
    std::ptr::read_unaligned(p) == 0
}

unsafe extern "system" fn hooked_notify(message: u32, data: *const NOTIFYICONDATAW) -> BOOL {
    let pending = if data.is_null() {
        None
    } else {
        prepare(message, &*data)
    };
    let original = ORIGINAL.load(Ordering::Relaxed);
    let result = if original == 0 {
        BOOL(0)
    } else {
        // SAFETY: the address is the unmodified Shell_NotifyIconW export.
        let call: NotifyFn = std::mem::transmute(original);
        unsafe { call(message, data) }
    };
    if result.as_bool() {
        if let Some(entry) = pending {
            commit(message, entry);
        }
    }
    result
}

fn prepare(message: u32, data: &NOTIFYICONDATAW) -> Option<TrayCacheEntry> {
    if message != NIM_ADD.0 && message != NIM_MODIFY.0 && message != NIM_DELETE.0 {
        return None;
    }
    let mut cache = TrayCache::read();
    let key = cache_key(data);
    let slot = slot_for(&mut cache, key.0, key.1, message != NIM_DELETE.0)?;
    let entry = &mut cache.entries[slot];
    if message == NIM_DELETE.0 {
        return Some(TrayCacheEntry {
            owner_hwnd: key.0,
            callback_id: key.1,
            ..TrayCacheEntry::default()
        });
    }
    let stamp = next_stamp(entry, cache.sequence);
    entry.used = 1;
    entry.pid = unsafe { GetCurrentProcessId() };
    entry.owner_hwnd = data.hWnd.0 as u64;
    entry.callback_id = key.1;
    entry.callback_message = data.uCallbackMessage;
    entry.flags = data.uFlags.0;
    entry.guid = guid_bytes(&data.guidItem);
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
    if data.uFlags.0 & NIF_ICON.0 != 0 && !data.hIcon.0.is_null() {
        if let Some(bitmap) = icon_pixels(data.hIcon) {
            entry.width = TRAY_ICON_SIZE as u32;
            entry.height = TRAY_ICON_SIZE as u32;
            entry.rgba = bitmap;
        }
    }
    entry.stamp = stamp;
    Some(*entry)
}

/// Keep the first-registration stamp so icon updates do not reorder the panel.
fn next_stamp(entry: &TrayCacheEntry, sequence: u64) -> u64 {
    if entry.used != 0 && entry.stamp != 0 {
        entry.stamp
    } else {
        sequence.wrapping_add(1)
    }
}

fn commit(message: u32, entry: TrayCacheEntry) {
    let name: Vec<u16> = TRAY_CACHE_MUTEX
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let Some(_lock) = CacheLock::acquire(&name) else {
        return;
    };
    {
        let mut cache = TrayCache::read();
        let key = (entry.owner_hwnd, entry.callback_id);
        let Some(slot) = slot_for(&mut cache, key.0, key.1, message != NIM_DELETE.0) else {
            return;
        };
        if message == NIM_DELETE.0 {
            cache.entries[slot] = TrayCacheEntry::default();
        } else {
            cache.entries[slot] = entry;
        }
        cache.sequence = cache.sequence.wrapping_add(1);
        cache.refresh_count();
        let _ = cache.write();
    }
    let raw = DOCK.load(Ordering::Relaxed);
    if raw != 0 {
        // SAFETY: a destroyed hwnd only makes PostMessageW fail.
        unsafe {
            let hwnd = HWND(raw as *mut c_void);
            let _ = PostMessageW(Some(hwnd), 0x0801, WPARAM(0), LPARAM(0));
        }
    }
}

fn slot_for(cache: &mut TrayCache, hwnd: u64, id: u32, allow_new: bool) -> Option<usize> {
    if let Some(slot) = cache
        .entries
        .iter()
        .position(|e| e.used != 0 && e.owner_hwnd == hwnd && e.callback_id == id)
    {
        return Some(slot);
    }
    if let Some(slot) = cache.entries.iter().position(|e| e.used == 0) {
        return Some(slot);
    }
    if allow_new && cache.entries.len() < MAX_TRAY_ICONS {
        cache.entries.push(TrayCacheEntry::default());
        return Some(cache.entries.len() - 1);
    }
    None
}

fn cache_key(data: &NOTIFYICONDATAW) -> (u64, u32) {
    let hwnd = data.hWnd.0 as u64;
    if data.uFlags.0 & NIF_GUID.0 != 0 {
        let guid = guid_bytes(&data.guidItem);
        let id = u32::from_le_bytes([guid[0], guid[1], guid[2], guid[3]]);
        (hwnd, id)
    } else {
        (hwnd, data.uID)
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
}
