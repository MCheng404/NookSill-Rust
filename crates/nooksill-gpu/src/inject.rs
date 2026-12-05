//! Remote injection of the hook DLL into the shell process.
//!
//! `SetWindowsHookEx(WH_GETMESSAGE)` reaches ordinary GUI applications but never
//! `explorer.exe`, so the shell has to be loaded explicitly. `LoadLibraryW` runs
//! the DLL's `DllMain`, and the probe starts its work from there on its own
//! thread once the loader lock is released.

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::{s, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::Debug::WriteProcessMemory;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Memory::{
    VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE,
};
use windows::Win32::System::Threading::{
    CreateRemoteThread, GetExitCodeThread, OpenProcess, WaitForSingleObject, PROCESS_CREATE_THREAD,
    PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};

/// How long to wait for the remote `LoadLibraryW` to return.
const LOAD_TIMEOUT_MS: u32 = 5000;

/// PID of the process that owns the taskbar, or `None` when it is missing.
#[must_use]
pub fn shell_pid() -> Option<u32> {
    // SAFETY: the class name is a static wide string.
    let window = unsafe { FindWindowW(windows::core::w!("Shell_TrayWnd"), PCWSTR::null()) }.ok()?;
    let mut pid = 0_u32;
    // SAFETY: `pid` is a writable u32 for the duration of the call.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut pid)) };
    (pid != 0).then_some(pid)
}

/// Load `dll` into `pid`; returns whether the remote load succeeded.
///
/// Every failure path returns false: a shell that refuses the load must never
/// take the Dock down with it.
#[must_use]
pub fn inject(pid: u32, dll: &Path) -> bool {
    let mut wide: Vec<u16> = dll.as_os_str().encode_wide().collect();
    wide.push(0);
    let bytes = wide.len() * std::mem::size_of::<u16>();
    // SAFETY: handles are closed on every path below; the remote buffer is
    // released once the thread has finished.
    unsafe {
        let Ok(process) = OpenProcess(
            PROCESS_CREATE_THREAD
                | PROCESS_QUERY_INFORMATION
                | PROCESS_VM_OPERATION
                | PROCESS_VM_WRITE
                | PROCESS_VM_READ,
            false,
            pid,
        ) else {
            return false;
        };
        let remote = VirtualAllocEx(
            process,
            None,
            bytes,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        );
        if remote.is_null() {
            let _ = CloseHandle(process);
            return false;
        }
        let mut written = 0_usize;
        let copied = WriteProcessMemory(
            process,
            remote,
            wide.as_ptr().cast(),
            bytes,
            Some(&raw mut written),
        )
        .is_ok()
            && written == bytes;
        let loaded = copied && run_loader(process, remote);
        let _ = VirtualFreeEx(process, remote, 0, MEM_RELEASE);
        let _ = CloseHandle(process);
        loaded
    }
}

/// Start `LoadLibraryW` in the target with the remote path as its argument.
unsafe fn run_loader(process: HANDLE, path: *mut c_void) -> bool {
    // SAFETY: kernel32 is mapped in this process, so its export address is the
    // same address the remote thread will jump to.
    let Some(load) = (unsafe { GetModuleHandleW(windows::core::w!("kernel32.dll")) })
        .ok()
        .and_then(|module| unsafe { GetProcAddress(module, s!("LoadLibraryW")) })
    else {
        return false;
    };
    // SAFETY: `LoadLibraryW` takes one pointer argument, which is what the
    // remote thread passes in its parameter slot.
    let start: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { std::mem::transmute(load) };
    let Ok(thread) =
        (unsafe { CreateRemoteThread(process, None, 0, Some(start), Some(path), 0, None) })
    else {
        return false;
    };
    // SAFETY: the thread handle is owned by this function.
    let waited = unsafe { WaitForSingleObject(thread, LOAD_TIMEOUT_MS) };
    let mut exit = 0_u32;
    // SAFETY: the handle stays open until after this query.
    let loaded = unsafe { GetExitCodeThread(thread, &raw mut exit) }.is_ok() && exit != 0;
    // SAFETY: the handle is closed once after the wait.
    unsafe {
        let _ = CloseHandle(thread);
    }
    waited.0 == 0 && loaded
}

/// Load the hook DLL into the shell when the probe is enabled.
///
/// Returns whether the remote load ran; a missing module or a refused handle is
/// reported and otherwise ignored.
pub fn inject_into_shell() -> bool {
    let Some(pid) = shell_pid() else {
        eprintln!("[inject] no Shell_TrayWnd found");
        return false;
    };
    let Some(dll) = crate::menu_hook::dll_path() else {
        eprintln!("[inject] hook DLL not found beside the exe");
        return false;
    };
    let ok = inject(pid, &dll);
    eprintln!(
        "[inject] {} pid={pid} path={}",
        if ok { "loaded" } else { "failed" },
        dll.display()
    );
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_process_is_discoverable() {
        // The taskbar exists on any interactive session; a headless test host
        // simply skips the check.
        if let Some(pid) = shell_pid() {
            assert_ne!(pid, std::process::id());
        }
    }

    #[test]
    fn a_missing_module_never_loads() {
        let path = std::env::temp_dir().join("nooksill-does-not-exist.dll");
        assert!(!inject(std::process::id(), &path));
    }
}
