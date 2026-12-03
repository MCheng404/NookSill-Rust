//! Relaunch the dock once this process has exited.
//!
//! The single-instance mutex is global, so a new process started while this one
//! is still alive would only summon the old window and quit (ADR-015). A
//! detached `cmd` therefore waits for the exe to leave the process list first,
//! the same handshake the update swap script uses.
//!
//! Call this only after `App` is dropped: the mutex handle, the AppBar
//! reservation and the pending config write are all released there, and the new
//! process must read the config the old one just flushed.

use std::path::Path;

use windows::Win32::System::Threading::CREATE_NO_WINDOW;

/// Spawn the waiter and return. The caller still has to exit.
pub fn after_exit() -> Result<(), std::io::Error> {
    let current = std::env::current_exe()?;
    // Distinct from nooksill-update.cmd so an update and a restart cannot
    // overwrite each other's script.
    let script = std::env::temp_dir().join("nooksill-restart.cmd");
    std::fs::write(&script, script_body(&current))?;
    spawn_hidden_script(&script)
}

/// Run a batch script with no console window at all.
///
/// Spawning `cmd` from a GUI process makes Windows allocate a *visible* console
/// for it, and `start "" /min script.cmd` allocates a second, minimized one that
/// stays behind as an empty window after the relaunch. `/min` only ever affected
/// the started window, never the outer `cmd`. Running the script directly under
/// `CREATE_NO_WINDOW` leaves exactly one invisible console, which ends with the
/// script.
pub(crate) fn spawn_hidden_script(script: &Path) -> Result<(), std::io::Error> {
    use std::os::windows::process::CommandExt;
    let (args, flags) = hidden_cmd(script);
    std::process::Command::new("cmd")
        .args(args)
        .creation_flags(flags)
        .spawn()?;
    Ok(())
}

/// Arguments and creation flags for that run. Pure so the no-window contract can
/// be asserted without spawning anything.
pub(crate) fn hidden_cmd(script: &Path) -> (Vec<std::ffi::OsString>, u32) {
    (
        vec!["/C".into(), script.as_os_str().to_os_string()],
        CREATE_NO_WINDOW.0,
    )
}

/// Pure so the wait loop can be asserted without spawning `cmd`.
pub(crate) fn script_body(current: &Path) -> String {
    let exe_name = current
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("nooksill-dock.exe");
    format!(
        "@echo off\r\n\
         :wait\r\n\
         tasklist /FI \"IMAGENAME eq {exe_name}\" 2>nul | find /I \"{exe_name}\" >nul\r\n\
         if not errorlevel 1 (\r\n\
         \tping -n 2 127.0.0.1 >nul\r\n\
         \tgoto wait\r\n\
         )\r\n\
         start \"\" \"{current}\"\r\n\
         del \"%~f0\"\r\n",
        current = current.display(),
    )
}

#[cfg(test)]
mod tests {
    use super::{hidden_cmd, script_body};
    use std::path::Path;

    /// Both reported symptoms live here: a visible console flashing on restart,
    /// and an empty minimized console left behind afterwards. `start` is what
    /// created the second console, and the missing flag is what showed the first.
    #[test]
    fn the_script_runs_without_any_console_window() {
        let (args, flags) = hidden_cmd(Path::new(r"C:\Temp\nooksill-restart.cmd"));
        assert_eq!(args.len(), 2, "only /C and the script path");
        assert_eq!(args[0], std::ffi::OsString::from("/C"));
        assert_eq!(
            args[1],
            std::ffi::OsString::from(r"C:\Temp\nooksill-restart.cmd")
        );
        assert!(
            !args.iter().any(|a| a == "start" || a == "/min"),
            "start would allocate a second console that outlives the relaunch"
        );
        assert_ne!(
            flags & windows::Win32::System::Threading::CREATE_NO_WINDOW.0,
            0,
            "cmd spawned from a GUI process otherwise gets a visible console"
        );
    }

    /// The relaunch must come after the wait loop, or the new instance hits the
    /// mutex still held by the old one and only raises its window.
    #[test]
    fn the_relaunch_waits_for_the_old_process_to_leave() {
        let body = script_body(Path::new(r"C:\Dock\NookSill.exe"));
        let wait = body.find(":wait").expect("wait label");
        let start = body.find("start \"\"").expect("relaunch");
        assert!(wait < start, "relaunch must follow the wait loop");
        assert!(body.contains("goto wait"), "the loop must repeat");
        assert!(body.contains("NookSill.exe"), "waits on this exe's name");
        assert!(
            body.contains(r#"start "" "C:\Dock\NookSill.exe""#),
            "relaunches this exe"
        );
        assert!(
            body.ends_with("del \"%~f0\"\r\n"),
            "the script removes itself"
        );
        assert!(!body.contains("move "), "a restart must not touch the exe");
    }

    /// A path with spaces must stay quoted, or `start` treats the first token as
    /// the window title and launches the wrong thing.
    #[test]
    fn a_path_with_spaces_stays_quoted() {
        let body = script_body(Path::new(r"C:\Program Files\Nook Sill\Dock.exe"));
        assert!(body.contains(r#"start "" "C:\Program Files\Nook Sill\Dock.exe""#));
    }
}
