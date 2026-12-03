//! The Dock window: a real dock, not the settings window.
//!
//! Reuses the presentation pipeline from [`nooksill_gpu::frame::FrameRenderer`]
//! (offscreen render, readback, `UpdateLayeredWindow`) and only swaps the
//! content for [`nooksill_gpu::dock::Dock`].
//!
//! Esc quits. Hovering magnifies an icon and shows its label bubble.

// GUI subsystem: double clicking the exe must not open a console window.
#![windows_subsystem = "windows"]

use std::collections::HashMap;
use std::time::{Duration, Instant};

use frame_slot::FrameSlot;
use nooksill_core::clock;
use nooksill_core::clock::ClockLine;
use nooksill_core::config::{Config, DockMode, Edge, Key};
use nooksill_core::group;
use nooksill_core::ini::Ini;
use nooksill_core::item::{Item, ItemKind};
use nooksill_core::layout;
use nooksill_core::layout::Rect as LRect;
use nooksill_core::running;
use nooksill_core::smoke::{Tuning, PALETTE};
use nooksill_core::store;
use nooksill_core::tool::ToolState;
use nooksill_gpu::calendar_win::CalendarWindow;
use nooksill_gpu::cc_win::CcWindow;
use nooksill_gpu::dock::{Dock, DockItem};
use nooksill_gpu::edit_win::{EditField, EditRequest, EditSlot};
use nooksill_gpu::frost::Spec as FrostSpec;
use nooksill_gpu::gpu::Gpu;
use nooksill_gpu::group_win::{FanSpec, GroupAction, GroupKid, GroupWindow};
use nooksill_gpu::launchpad_win::LaunchpadWindow;
use nooksill_gpu::menu::{Menu, MenuCmd};
use nooksill_gpu::note_win::{NoteAction, NoteWindow};
use nooksill_gpu::resmon_win::ResMonWindow;
use nooksill_gpu::settings_win::{self, SettingsWindow};
use nooksill_gpu::smoke::{SmokeFx, View as SmokeView};
use nooksill_gpu::tool_win::ToolWindow;
use nooksill_gpu::tray_win::{TrayCmd, TrayWindow};
use nooksill_gpu::worker::{
    DiskWriter, IconLoader, IconRequest, OpenJob, Opener, ScanInput, Scanner, TrayList, TrayLoader,
    Waker, WriteJob, WM_APP_WAKE,
};
use nooksill_platform::app_window;
use nooksill_platform::appbar::{self, AppBar};
use nooksill_platform::display;
use nooksill_platform::launch;
use nooksill_platform::occlusion;
use nooksill_platform::preview::Placement;
use nooksill_platform::shortcut;
use nooksill_platform::single_instance::SingleInstance;
use nooksill_platform::sysact;
use nooksill_platform::theme;
use nooksill_platform::Paths;
use nooksill_settings::{Command, ItemEdit, SettingsState};
use std::pin::Pin;
use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, ScreenToClient, UpdateWindow, PAINTSTRUCT,
};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{IDropTarget, OleInitialize, RegisterDragDrop, RevokeDragDrop};
use windows::Win32::System::SystemServices::MK_SHIFT;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetWindowLongPtrW,
    GetWindowRect, MessageBoxW, MsgWaitForMultipleObjectsEx, PeekMessageW, PostQuitMessage,
    RegisterClassW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, GWLP_USERDATA, HWND_TOPMOST, MA_NOACTIVATE, MB_ICONERROR, MB_OK, MSG,
    MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SW_HIDE, SW_SHOW, SW_SHOWNA, WM_CAPTURECHANGED, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_DROPFILES, WM_ERASEBKGND, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT, WM_QUIT, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

fn main() {
    if std::env::args().any(|arg| arg == "--menu-hook-probe") {
        // SAFETY: attaching to the parent console has no side effect when it
        // fails, which is the double-click case.
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
        std::process::exit(menu_hook_probe());
    }
    // A GUI subsystem process has no console, so a trace flag attaches to the
    // parent console to keep `eprintln!` visible. A double click has no parent
    // console and the failed attach is harmless.
    if trace::any() {
        // SAFETY: attaching to the parent console has no side effect when it
        // fails, which is the double click case.
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    // Panics and early errors must surface as a window, otherwise a double
    // click looks like nothing happened. Only the main thread pops up: a
    // worker panic must not block the user behind a modal dialog.
    let main_thread = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        eprintln!("{info}");
        if std::thread::current().id() == main_thread {
            fatal(&nooksill_core::i18n::fmt(
                "Unexpected error: {0}",
                &[info.to_string().as_str()],
            ));
        }
    }));
    if let Err(e) = run() {
        fatal(&e.to_string());
    }
}

/// Headless safety report for the installed menu-hook DLL.
fn menu_hook_probe() -> i32 {
    let report = nooksill_gpu::menu_hook::probe();
    let hash: String = report.sha256.iter().map(|b| format!("{b:02x}")).collect();
    println!("path={}", report.path.display());
    println!("ok={} reason={}", report.ok, report.reason);
    println!(
        "machine=0x{:04X} installed={}",
        report.machine, report.installed
    );
    println!("sha256={hash}");
    if let Some(info) = report.info {
        println!(
            "magic=0x{:08X} version={} caps=0x{:08X} reserved={}",
            info.magic, info.version, info.caps, info.reserved
        );
    }
    i32::from(!report.ok)
}

/// Last resort without a console: pop a window instead of exiting silently.
fn fatal(message: &str) {
    let text: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let title: Vec<u16> = "NookSill"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: both pointers refer to NUL-terminated UTF-16 buffers on the
    // stack of this function.
    unsafe {
        MessageBoxW(
            None,
            windows::core::PCWSTR(text.as_ptr()),
            windows::core::PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let Some(mut app) = App::boot()? else {
        // `None` means another instance is running, which is a normal exit.
        return Ok(());
    };
    let outcome = {
        // OLE drop target: `DragOver` drives the live insertion gap, `Drop`
        // parses CF_HDROP. After a successful `RegisterDragDrop` OLE wins and
        // `WM_DROPFILES` stops firing; if it fails, the `DragAcceptFiles`
        // registered in `boot()` takes over without the live gap.
        // SAFETY: this thread is the UI thread (STA), so the OLE callbacks run
        // on the same thread as the message loop.
        unsafe {
            let _ = OleInitialize(None);
        }
        let target: IDropTarget = nooksill_gpu::drop_target::DockDropTarget::new(app.hwnd).into();
        let registered = unsafe { RegisterDragDrop(app.hwnd, &target) }.is_ok();
        if !registered {
            eprintln!("OLE 拖放注册失败，回退到 WM_DROPFILES（无动态让位）");
        }
        let r = app.run();
        // Save whatever the debounce window still holds, on the normal and the
        // error exit path alike; this also joins the writer thread.
        app.flush_pending_writes();
        if registered {
            // Revoke while the window is still alive, so no COM callback
            // reaches a destroyed window.
            unsafe {
                let _ = RevokeDragDrop(app.hwnd);
            }
        }
        // `target` is dropped at the end of the block, after RevokeDragDrop.
        r
    };
    // Drop `App` first (it unregisters the AppBar and releases the
    // single-instance lock), then hand over the replacement script: it waits
    // for this process to exit.
    let pending = app.pending_update.take();
    let silent = app.pending_silent;
    let restart = app.pending_restart;
    drop(app);
    if let Some(staged) = pending {
        // Automatic updates only swap the file; the next manual launch starts
        // the new build. Manual "restart and update" also restarts here.
        if silent {
            nooksill_platform::update::install_on_exit(&staged)?;
        } else {
            nooksill_platform::update::apply_and_restart(&staged)?;
        }
    } else if restart {
        // An update already relaunches, so the two must not both fire.
        nooksill_platform::restart::after_exit()?;
    }
    outcome
}

mod trace {
    use std::sync::LazyLock;

    fn flag(name: &'static str) -> bool {
        std::env::var_os(name).is_some()
    }

    /// Detailed logs for geometry, reordering, clicks and scanning.
    pub fn geom() -> bool {
        static V: LazyLock<bool> = LazyLock::new(|| flag("NOOKSILL_GEOM"));
        *V
    }

    /// Logs the fullscreen detection decisions.
    pub fn fs() -> bool {
        static V: LazyLock<bool> = LazyLock::new(|| flag("NOOKSILL_FS_TRACE"));
        *V
    }

    /// Logs the message flow of the menu window.
    pub fn menu() -> bool {
        static V: LazyLock<bool> = LazyLock::new(|| flag("NOOKSILL_MENU_TRACE"));
        *V
    }

    /// Logs the decisions of the click-outside-to-close rule.
    pub fn popup() -> bool {
        static V: LazyLock<bool> = LazyLock::new(|| flag("NOOKSILL_POPUP_TRACE"));
        *V
    }

    /// Prints one line per second with the real frame count (`NOOKSILL_FPS=1`).
    ///
    /// This is how the idle promise is verified: a fully hidden Dock must
    /// print nothing at all.
    pub fn fps() -> bool {
        static V: LazyLock<bool> = LazyLock::new(|| flag("NOOKSILL_FPS"));
        *V
    }

    /// Whether any trace flag is on.
    ///
    /// Only then is attaching the parent console worth it: a GUI subsystem
    /// process has no console and would drop every `eprintln!`.
    pub fn any() -> bool {
        static V: LazyLock<bool> = LazyLock::new(|| {
            geom()
                || fs()
                || menu()
                || popup()
                || fps()
                || flag("NOOKSILL_SETTINGS_PERF")
                || flag("NOOKSILL_GEOM")
                || flag("NOOKSILL_TRACE")
        });
        *V
    }
}

/// All mutable state of a Dock session.
struct App {
    hwnd: HWND,
    /// Created on first use: CPU mode must not pay the driver floor until a
    /// panel, menu or the settings window actually needs a device (ADR-119).
    gpu: Option<Gpu>,
    frame: FrameSlot,
    /// Owns the global toggle hotkey; `Drop` unregisters it.
    global_hotkey: nooksill_platform::hotkey::GlobalHotkey,
    /// Second global hotkey; always enabled, opens the Launchpad window.
    launchpad_hotkey: nooksill_platform::hotkey::GlobalHotkey,
    /// Combo and enabled flag last applied, so rebinding runs only on change.
    hotkey_applied: (nooksill_core::hotkey::Hotkey, bool),
    /// The last rebind failed and the settings status line holds our message.
    hotkey_conflict: bool,
    /// Must be on the heap: `wndproc` stores its address in `GWLP_USERDATA`,
    /// and the `Box` content does not move when `App` itself does.
    dock: Box<Dock>,
    paths: Paths,
    /// Full items with launch paths and resolved `.lnk` targets. `dock.items`
    /// holds only the display subset; both must stay in sync or a click
    /// launches the wrong thing.
    raw: Vec<Item>,
    dpi: i32,
    ppp: f32,
    /// Work area of the target monitor, in physical pixels.
    work: LRect,
    appbar: AppBar,
    /// Rect reserved by the AppBar; `None` means nothing was reserved.
    reserved: Option<LRect>,
    /// Monitor index and display-topology epoch the work rect and DPI were
    /// derived for. A settings change or a `WM_DISPLAYCHANGE` re-derives both
    /// (see `sync_monitor`); the AppBar reservation follows in the same step.
    monitor_for: (i32, u32),
    /// Screen coordinates of the window origin, in physical pixels.
    pos: (i32, i32),
    /// Window size, in physical pixels.
    size: (i32, i32),
    menu_slot: MenuSlot,
    /// Hover preview host: live thumbnails or a window-title list.
    preview_host: nooksill_platform::preview::PreviewHost,
    /// Item index the preview timer is currently armed for.
    preview_hot: Option<usize>,
    /// Time (ms) the pointer first settled on `preview_hot`.
    preview_since: Option<u64>,
    /// Item whose preview popup is currently open.
    preview_item: Option<usize>,
    /// Time (ms) the pointer left both the icon and the popup.
    preview_left_at: Option<u64>,
    /// Start of the grow-from-icon animation.
    preview_anim_at: Option<u64>,
    /// Placement at animation start and end.
    preview_from: Option<Placement>,
    preview_to: Option<Placement>,
    /// Edit popup (rename, create). Modal like the menu, so it reuses the
    /// same slot type.
    edit_slot: EditSlot,
    /// Group panel; preloaded unless `PreloadPanels` is off.
    group_slot: Option<Pin<Box<GroupWindow>>>,
    /// Index of the group shown by the group panel within `raw`.
    group_index: Option<usize>,
    /// Folder the cursor is dwelling on, and when it started.
    folder_hover: Option<(usize, u64)>,
    /// No hover-open before this time (ms), so closing a panel cannot reopen it.
    folder_cooldown_ms: u64,
    /// Notes panel; preloaded unless `PreloadPanels` is off.
    note_slot: Option<Pin<Box<NoteWindow>>>,
    /// All notes; the source of truth, written back as a whole `[Notes]`.
    notes: nooksill_core::note::NoteBook,
    settings_slot: Option<Pin<Box<SettingsWindow>>>,
    /// Channel of the background update check and download thread. The UI
    /// thread only `try_recv`.
    update_rx: Option<std::sync::mpsc::Receiver<UpdateMsg>>,
    /// When the update worker last said anything; a watchdog drops the channel
    /// after `UPDATE_STALL` of silence (panicked thread, wedged transfer).
    update_started: Option<Instant>,
    /// The release info received last, needed for the download.
    update_release: Option<nooksill_platform::update::Release>,
    /// The downloaded file that passed verification.
    update_staged: Option<std::path::PathBuf>,
    /// Pending replacement to run after exit. It must not call
    /// `process::exit` inside `apply_update`: that skips the destructors, so
    /// the AppBar reservation and the config write are lost.
    pending_update: Option<std::path::PathBuf>,
    /// Silent replacement: swap on exit without restarting the process.
    pending_silent: bool,
    /// Relaunch after exit because a graphics setting changed. Both the frame
    /// path and the adapter are fixed at boot, so they cannot be applied live.
    pending_restart: bool,
    /// `(GpuAccel, Adapter)` as last seen, so a change is detected once.
    gfx_key: (bool, String),
    /// Last `(instant, bytes)` sample, for the download rate.
    update_rate: Option<(Instant, u64)>,

    // Background threads. The UI thread only `try_recv`, it never waits.
    /// Icon loading (shell and COM, serialised).
    icons: IconLoader,
    /// Run state and occlusion detection, both need `EnumWindows` and share
    /// one thread.
    scanner: Scanner,
    /// Window counts from the last scan, keyed by lowercase exe path.
    window_counts: HashMap<String, usize>,
    /// When the system samples were last refreshed, for the resource monitor
    /// card.
    /// One background thread samples every resource the panel can show.
    sampler: nooksill_gpu::SysSampler,
    /// System tray panel, opened from the tray card on the bar.
    tray_slot: Option<Pin<Box<TrayWindow>>>,
    /// Return-to-desktop state; remembers the windows it minimised.
    desktop: nooksill_platform::sysact::DesktopToggle,
    /// Foreground/menu hooks; dropping them unregisters.
    overlay: Option<nooksill_platform::overlay::OverlayWatch>,
    /// Window the Dock was lowered below, `None` while topmost.
    overlay_below: Option<isize>,
    /// In-flight tray enumeration; only one at a time.
    tray_list: Option<TrayLoader>,
    /// Last `Shell_NotifyIcon` cache sequence applied to the panel.
    tray_seq: u64,
    /// Earliest next cache refresh, used to coalesce registration bursts.
    tray_auto_at: Option<Instant>,
    /// Resource monitor detail panel; preloaded unless `PreloadPanels` is off.
    resmon_slot: Option<Pin<Box<ResMonWindow>>>,
    /// Timer and todo panel; preloaded unless `PreloadPanels` is off.
    tool_slot: Option<Pin<Box<ToolWindow>>>,
    /// Calendar popup; preloaded unless `PreloadPanels` is off.
    calendar_slot: Option<Pin<Box<CalendarWindow>>>,
    /// Control centre panel; preloaded unless `PreloadPanels` is off (COM).
    cc_slot: Option<Pin<Box<CcWindow>>>,
    /// Launchpad, created lazily and only once: it owns an icon thread.
    launchpad_slot: Option<Pin<Box<LaunchpadWindow>>>,
    /// `NOOKSILL_DEBUG_OPEN` is handled exactly once.
    debug_opened: bool,
    /// When the last frame was laid out. Animations advance by real elapsed
    /// time, not by frame count.
    last_layout: Instant,
    /// Whether the system timer precision is currently raised to 1 ms.
    timer_raised: bool,
    /// Click-outside-to-close for the panels, by polling global mouse buttons.
    ///
    /// No mouse capture is used, see the note at the top of
    /// [`nooksill_gpu::popup`]: only the foreground window can capture the
    /// mouse and the Dock never takes the foreground.
    watcher: nooksill_gpu::popup::Watcher,
    /// Whether a panel was open in the previous round, used to reset
    /// `watcher` at the moment a panel opens.
    panel_was_open: bool,
    /// When the CPU path last had nothing open, so the device can be given
    /// back after a quiet spell. `None` while anything is open or GPU is on.
    gpu_idle_since: Option<Instant>,
    /// When the last app was launched, in milliseconds since process start.
    ///
    /// See [`LAUNCH_GRACE_MS`]: a freshly launched app often appears maximized
    /// or fullscreen, and an immediate check would make the Dock hide and
    /// come back.
    last_launch_ms: Option<u64>,
    /// Timer snapshot from the startup ini read; preload and lazy open reuse it.
    tool_state: ToolState,
    /// When the timer panel changes should hit the disk, debounced together
    /// with the config.
    tool_save_at: Option<Instant>,
    /// The last printed widget geometry, printed only on change.
    widgets_dump: String,
    /// Frame count of the current second and its start time.
    fps_frames: u32,
    /// Total cost of those frames, in milliseconds.
    fps_ms: f64,
    fps_at: Instant,
    /// Ambient smoke around the bar.
    smoke: SmokeFx,
    /// Material silhouette for the system-backdrop mode, rebuilt each frame.
    clips: Vec<nooksill_gpu::present::Clip>,
    /// The DWM accent colour, read once at startup: it only changes when the
    /// user switches the theme, which sends `WM_SETTINGCHANGE`.
    accent: [f32; 3],
    /// Cached **system** dark mode. `theme::is_dark()` reads the registry
    /// every time, but a theme change also wakes the loop, so there is no
    /// need to ask every frame. `cfg.dock_is_dark()` only reads a config
    /// field and is still evaluated per frame.
    system_dark: bool,
    /// Number of appearance changes handled so far (see [`Dock::look_epoch`]).
    look_epoch: u32,
    /// ini writer (serial, so ordering is automatic).
    disk: DiskWriter,
    /// Launches and activates apps through `ShellExecuteW`.
    opener: Opener,

    /// Earliest unsaved change; `None` means nothing is pending.
    ///
    /// Items and config **share one debounce window**: one drag can change
    /// the order, one slider drag can change dozens of values, and writing
    /// each time would rewrite the whole UTF-16 file every frame.
    dirty_at: Option<Instant>,
    /// Items to write back; `None` means the `[Items]` section is unchanged.
    dirty_items: Option<Vec<Item>>,
    /// Notes to write back; `None` means the `[Notes]` section is unchanged.
    dirty_notes: Option<Box<nooksill_core::note::NoteBook>>,
    /// Config to write back; `None` means the `[Settings]` section is unchanged.
    dirty_cfg: Option<Box<Config>>,

    /// Latest occlusion result from the scanner, used for smart hide only.
    covered: bool,
    /// Temp items for running apps that are not pinned.
    ///
    /// They live in memory only, never in the ini, but they **can be
    /// reordered**: the bar may hold nothing but running apps
    /// (`[Items] Count=0`), and a fixed order there would leave no room for
    /// drag sorting. The new order is written to `temp_keys` and the scanner
    /// thread keeps it. They are always the **last** section of `dock.items`,
    /// so `dock.items[i]` and `raw[i]` still match one to one for
    /// `i < raw.len()` and the existing click and menu indices keep working.
    temps: Vec<Item>,
    /// Lowercased exe names of the last round of temp items, used to decide
    /// whether the list has to be rebuilt and to keep the order stable.
    temp_keys: Vec<String>,
    /// The item list has to be rebuilt, but a drag is in progress.
    ///
    /// `replace_items` clears `drag`, `press` and `hover`, so rebuilding
    /// during a drag would break the drag the moment the icon moved.
    items_stale: bool,
    /// The parameters last sent to the scanner thread; `None` means none.
    ///
    /// The whole `ScanInput` is kept rather than individual fields: any
    /// change to it requires a resend, and tracking fields separately leads
    /// to a new value that never takes effect.
    scan_sent: Option<ScanInput>,

    /// Whether the window is currently excluded from screen capture.
    ///
    /// Frost reads what is *behind* the bar, and the only way Windows allows
    /// that is `WDA_EXCLUDEFROMCAPTURE`: without it the capture is a blur of
    /// the bar itself, which converges on a flat wash. The trade-off is that
    /// the bar disappears from screenshots and recordings while it is on
    /// (see `DECISIONS.md`, ADR-080), so the affinity follows the setting and
    /// is dropped the moment frost is off.
    frost_excluded: bool,
    /// Whether the background capture thread is running.
    frost_live: bool,

    last_fs_check: Instant,
    fs_hidden: bool,
    /// Whether the foreground window is maximized, used to switch between the
    /// normal and maximized hide delays.
    fg_maximized: bool,
    /// `NOOKSILL_FAKE_MOUSE="u,v"`: pins the cursor for unattended screenshots.
    fake_mouse: Option<(f32, f32)>,
    /// `NOOKSILL_FAKE_COVERED=0/1`: overrides the occlusion result.
    fake_covered: Option<bool>,
    /// Result of the last "near" test, logged only under `NOOKSILL_GEOM=1`
    /// to show whether the expand or hide decision flipped.
    last_near: Option<bool>,
    start: Instant,
    /// Single instance mutex. It **must be a field**: as a local of `boot`
    /// it would be released the moment `boot` returns and a second instance
    /// could start.
    _guard: Option<SingleInstance>,
    /// Tray icon, unregistered on drop; `None` when creation failed, the Dock
    /// still runs without it.
    tray: Option<nooksill_platform::tray::Tray>,
}

/// Outcome of one message pump round.
enum Pumped {
    /// A message that changes the interface was handled (mouse, keyboard,
    /// timer, repaint request), so a frame is needed.
    Frames,
    /// Only a worker thread wake-up arrived (`WM_APP_WAKE`).
    ///
    /// It only interrupts the wait, it does **not** force a frame: whether to
    /// draw is decided by the dirty flag of each step.
    Wake,
    /// The queue is empty.
    Idle,
    /// `WM_QUIT` arrived.
    Quit,
}

mod auto_hide;
mod boot;
mod clicks;
mod drag;
mod frame_slot;
mod gfx_restart;
mod item_cmds;
mod item_edit;
mod menu_win;
mod misc;
mod panels_notes;
mod panels_state;
mod preload;
mod preview;
mod render;
mod resmon;
mod run_loop;
mod satellite;
mod settings_cmd;
mod sync;
mod sys;
mod tray_panel;
mod update;
mod wndproc;

use self::menu_win::MenuSlot;
use self::update::UpdateMsg;

#[cfg(test)]
mod tests;
