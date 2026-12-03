//! How many visible console windows does each relaunch pattern create, and who
//! owns the ones that stay behind?
//!
//! The dock is a GUI-subsystem process, so `cmd` spawned from it gets a console
//! of its own. The old relaunch used `cmd /C start "" /min script.cmd`, which
//! adds a second, minimized console for the batch. This counts visible
//! `ConsoleWindowClass` windows around both patterns from a GUI-subsystem
//! parent -- the only way to reproduce it, since a console parent would just
//! share its own console -- and names the owner of every window it sees, so a
//! leftover cannot be mistaken for a new one.
//!
//! The clean pattern is measured first, and every phase reports its delta
//! against the count taken immediately before it.
//!
//! Writes its findings to a file because a GUI subsystem has no stdout.
//!
//! ```text
//! cargo run --release -p nooksill-gpu --example console_leak -- [out_file]
//! ```

#![windows_subsystem = "windows"]

use std::os::windows::process::CommandExt;
use std::time::Duration;

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
};

/// Long enough that the batch is still alive when the first count is taken.
/// The marker proves the script ran to completion, so "no window" cannot be
/// mistaken for "never ran".
fn body(marker: &std::path::Path) -> String {
    format!(
        "@echo off\r\nping -n 4 127.0.0.1 >nul\r\necho done>\"{}\"\r\n",
        marker.display()
    )
}
/// The batch above needs about three seconds; wait well past that.
const SETTLE: Duration = Duration::from_millis(8000);

fn main() {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "D:/work/MiniDock-rs/scratch/console_leak.txt".to_string());
    let dir = std::env::temp_dir();
    let new_script = dir.join("nooksill-probe-new.cmd");
    let old_script = dir.join("nooksill-probe-old.cmd");
    let new_mark = dir.join("nooksill-probe-new.done");
    let old_mark = dir.join("nooksill-probe-old.done");
    let _ = std::fs::remove_file(&new_mark);
    let _ = std::fs::remove_file(&old_mark);
    let _ = std::fs::write(&new_script, body(&new_mark));
    let _ = std::fs::write(&old_script, body(&old_mark));
    let mut log = String::new();

    let base = consoles();
    log.push_str(&format!(
        "baseline: {} visible\n{}\n",
        base.len(),
        owners(&base)
    ));

    // Clean pattern first, so nothing from the old one can be counted here.
    let before = consoles().len();
    let ok = std::process::Command::new("cmd")
        .arg("/C")
        .arg(&new_script)
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .is_ok();
    std::thread::sleep(Duration::from_millis(900));
    let during = consoles();
    log.push_str(&format!(
        "NEW spawn ok={ok}, while running: {} (delta {:+})\n{}",
        during.len(),
        during.len() as i32 - before as i32,
        owners(&during)
    ));
    std::thread::sleep(SETTLE);
    let after = consoles();
    log.push_str(&format!(
        "NEW after finish: {} (delta {:+}), script completed={}\n{}\n",
        after.len(),
        after.len() as i32 - before as i32,
        new_mark.exists(),
        owners(&after)
    ));

    let before = consoles().len();
    let ok = std::process::Command::new("cmd")
        .args(["/C", "start", "", "/min"])
        .arg(&old_script)
        .spawn()
        .is_ok();
    std::thread::sleep(Duration::from_millis(900));
    let during = consoles();
    log.push_str(&format!(
        "OLD spawn ok={ok}, while running: {} (delta {:+})\n{}",
        during.len(),
        during.len() as i32 - before as i32,
        owners(&during)
    ));
    std::thread::sleep(SETTLE);
    let after = consoles();
    log.push_str(&format!(
        "OLD after finish: {} (delta {:+}), script completed={}\n{}",
        after.len(),
        after.len() as i32 - before as i32,
        old_mark.exists(),
        owners(&after)
    ));

    let _ = std::fs::write(&out, log);
    let _ = std::fs::remove_file(&new_script);
    let _ = std::fs::remove_file(&old_script);
    let _ = std::fs::remove_file(&new_mark);
    let _ = std::fs::remove_file(&old_mark);
}

/// Visible top-level console windows, as (hwnd, owning pid, title).
fn consoles() -> Vec<(isize, u32, String)> {
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let list = unsafe { &mut *(lparam.0 as *mut Vec<(isize, u32, String)>) };
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(hwnd, &mut buf) };
        let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        if class == "ConsoleWindowClass" && unsafe { IsWindowVisible(hwnd) }.as_bool() {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            let mut title = [0u16; 256];
            let t = unsafe { GetWindowTextW(hwnd, &mut title) };
            list.push((
                hwnd.0 as isize,
                pid,
                String::from_utf16_lossy(&title[..t.max(0) as usize]),
            ));
        }
        BOOL(1)
    }
    let mut list = Vec::new();
    unsafe {
        let _ = EnumWindows(
            Some(cb),
            LPARAM(&mut list as *mut Vec<(isize, u32, String)> as isize),
        );
    }
    list
}

fn owners(list: &[(isize, u32, String)]) -> String {
    let mut s = String::new();
    for (hwnd, pid, title) in list {
        s.push_str(&format!("    hwnd={hwnd} pid={pid} title={title:?}\n"));
    }
    s
}
