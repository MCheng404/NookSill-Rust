//! Context menu window: class registration, message loop and painting.

use super::misc::raw_input;
use super::sys::physical_xy;
use super::*;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

/// Menu window state, heap-allocated and published via `GWLP_USERDATA`.
pub(super) struct MenuWindow {
    pub(super) menu: Menu,
    pub(super) dark: bool,
    /// Modal loop exit flag.
    pub(super) done: bool,
    /// Chosen command; `None` together with `done` means cancelled.
    pub(super) cmd: Option<MenuCmd>,
    /// DPI scale: physical size derives from it, hit tests convert back.
    pub(super) ppp: f32,
    /// A new live background frame arrived; repaint once next round.
    pub(super) wake: bool,
    /// Background opacity, 0..1 (`MenuOp`).
    pub(super) opacity: f32,
}

pub(super) fn menu_ptr(hwnd: HWND) -> *mut MenuWindow {
    unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MenuWindow }
}

/// One keyboard action the menu understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MenuKey {
    /// Esc: close without running anything.
    Cancel,
    /// Up arrow: previous entry, wrapping past the first.
    Up,
    /// Down arrow: next entry, wrapping past the last.
    Down,
    /// Home: first entry.
    Home,
    /// End: last entry.
    End,
    /// Enter: run the hovered entry.
    Accept,
}

impl MenuKey {
    /// Map a `VK_*` code; `None` for keys the menu ignores.
    fn from_vk(vk: u32) -> Option<Self> {
        Some(match vk {
            0x1B => Self::Cancel,
            0x26 => Self::Up,
            0x28 => Self::Down,
            0x24 => Self::Home,
            0x23 => Self::End,
            0x0D => Self::Accept,
            _ => return None,
        })
    }
}

/// Keys the menu polls for, in priority order: Esc first, Enter last.
const MENU_KEYS: [(u32, MenuKey); 6] = [
    (0x1B, MenuKey::Cancel),
    (0x26, MenuKey::Up),
    (0x28, MenuKey::Down),
    (0x24, MenuKey::Home),
    (0x23, MenuKey::End),
    (0x0D, MenuKey::Accept),
];

/// Message wait while a menu is open, in milliseconds.
///
/// Also the worst-case keyboard latency: the keys are polled, not delivered, so
/// the wait has to end before a press is looked at. A menu is modal and short
/// lived, and a live frost frame wakes this wait anyway, so 50 ms costs no
/// idle power.
const KEY_POLL_MS: u32 = 50;

impl MenuWindow {
    /// Apply one keyboard action to the menu state.
    ///
    /// Enter with nothing hovered only closes, which matches releasing the
    /// mouse over padding. Navigation on an empty menu is a no-op.
    pub(super) fn key(&mut self, key: MenuKey) {
        let n = self.menu.entries.len();
        match key {
            MenuKey::Cancel => self.done = true,
            MenuKey::Accept => {
                self.cmd = self.menu.hover.and_then(|i| self.menu.cmd_at(i));
                self.done = true;
            }
            _ if n == 0 => {}
            // `set_hover` reports the change; the repaint test reads `hover`.
            MenuKey::Home => {
                let _ = self.menu.set_hover(Some(0));
            }
            MenuKey::End => {
                let _ = self.menu.set_hover(Some(n - 1));
            }
            // From no hover at all the arrow that has no neighbour picks the
            // far end: Up starts at the last entry, Down at the first.
            MenuKey::Up => {
                let next = self.menu.hover.map_or(n - 1, |i| (i + n - 1) % n);
                let _ = self.menu.set_hover(Some(next));
            }
            MenuKey::Down => {
                let next = self.menu.hover.map_or(0, |i| (i + 1) % n);
                let _ = self.menu.set_hover(Some(next));
            }
        }
    }
}

/// Global key watcher for the modal menu loop.
///
/// The menu is `WS_EX_NOACTIVATE` and never takes keyboard focus: `WM_KEYDOWN`
/// goes to whatever window the user was typing in and the menu never sees it.
/// The modal loop polls the global key state instead, the same way
/// `popup::Watcher` polls the mouse buttons. At most one press is reported per
/// poll and the priority of [`MENU_KEYS`] decides which, so a stray Enter can
/// never beat an Esc.
#[derive(Debug, Default)]
pub(super) struct MenuKeys {
    /// Held state per [`MENU_KEYS`] entry, for the released-to-held edge.
    held: [bool; MENU_KEYS.len()],
}

impl MenuKeys {
    /// Record the held state and swallow the pending press bits.
    ///
    /// Must run when the menu opens: the Enter, or the space of a keyboard
    /// shortcut, that opened it still sits in `GetAsyncKeyState`'s low bit and
    /// the first poll would read it as a fresh press and close the menu with a
    /// command the user never chose.
    pub(super) fn reset(&mut self) {
        for (i, (vk, _)) in MENU_KEYS.iter().enumerate() {
            // SAFETY: `GetAsyncKeyState` only reads global state.
            self.held[i] = unsafe { GetAsyncKeyState(*vk as i32) } < 0;
        }
    }

    /// One key pressed since the last call, if any.
    ///
    /// Both signals are needed, as in `popup::Watcher::poll`: the low bit means
    /// "pressed since the last call" but another caller of the API can consume
    /// it, while the held edge alone would miss a key that went down and up
    /// again inside one `MsgWaitForMultipleObjectsEx` wait. The low bit is
    /// what makes such a quick tap still count.
    pub(super) fn poll(&mut self) -> Option<MenuKey> {
        let mut hit = None;
        for (i, (vk, key)) in MENU_KEYS.iter().enumerate() {
            // SAFETY: `GetAsyncKeyState` only reads global state.
            let state = unsafe { GetAsyncKeyState(*vk as i32) };
            let held = state < 0;
            let pressed = (state & 1) != 0 || (held && !self.held[i]);
            self.held[i] = held;
            if pressed && hit.is_none() {
                hit = Some(*key);
            }
        }
        hit
    }
}

/// Client physical coordinates to logical points (`Menu::hit` takes logical).
pub(super) fn menu_logical(lparam: LPARAM, ppp: f32) -> (f32, f32) {
    let (x, y) = physical_xy(lparam);
    (x / ppp, y / ppp)
}

pub(super) unsafe extern "system" fn menu_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Non-layered frost modes hit-test the whole rect; give clear pixels back.
    if let Some(hit) = nooksill_gpu::present::hit::nchittest(hwnd, msg, lparam) {
        return hit;
    }
    unsafe {
        if trace::menu() {
            eprintln!("[menu-proc] msg=0x{msg:04X} wparam=0x{:X}", wparam.0);
        }
        match msg {
            // Never take focus, like the dock: focusing would defocus the
            // user's window and need an extra click after closing.
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            // Live background frame: request a repaint next round.
            WM_APP_WAKE => {
                let ptr = menu_ptr(hwnd);
                if !ptr.is_null() {
                    (*ptr).wake = true;
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let ptr = menu_ptr(hwnd);
                if !ptr.is_null() {
                    let (u, v) = menu_logical(lparam, (*ptr).ppp);
                    let hit = (*ptr).menu.hit(u, v);
                    (*ptr).menu.set_hover(hit);
                    // The menu captures the mouse on open and no `WM_SETCURSOR`
                    // arrives while captured, so the cursor is set here.
                    nooksill_gpu::cursor::set_hand_if(hit.is_some());
                }
                LRESULT(0)
            }
            // The menu answers its own cursor: a null class cursor shows the
            // busy cursor. Hand over entries, arrow over separators and padding.
            WM_SETCURSOR => {
                let mut on_item = false;
                let ptr = menu_ptr(hwnd);
                if !ptr.is_null() {
                    if let Some((u, v)) = nooksill_gpu::cursor::client_pos(hwnd) {
                        let ppp = (*ptr).ppp;
                        on_item = (*ptr).menu.hit(u / ppp, v / ppp).is_some();
                    }
                }
                nooksill_gpu::cursor::set_hand_if(on_item);
                LRESULT(1)
            }
            // A press outside the menu rect cancels. This relies on capture:
            // the menu has no focus, so clicks on other windows are never
            // forwarded here.
            WM_LBUTTONDOWN => {
                let ptr = menu_ptr(hwnd);
                if !ptr.is_null() {
                    let (u, v) = menu_logical(lparam, (*ptr).ppp);
                    let (w, h) = (*ptr).menu.logical_size();
                    if u < 0.0 || v < 0.0 || u > w || v > h {
                        (*ptr).done = true;
                    }
                }
                LRESULT(0)
            }
            // Release picks. `hit` may be `None` (separator or padding) and the
            // menu must still close: that press selected nothing.
            WM_LBUTTONUP => {
                let ptr = menu_ptr(hwnd);
                if !ptr.is_null() {
                    let (u, v) = menu_logical(lparam, (*ptr).ppp);
                    (*ptr).cmd = (*ptr).menu.hit(u, v).and_then(|i| (*ptr).menu.cmd_at(i));
                    (*ptr).done = true;
                }
                LRESULT(0)
            }
            // Fallback only: this window is `WS_EX_NOACTIVATE`, so the keys a
            // user presses go to their own window and the modal loop polls
            // them globally (see `MenuKeys`). Should the menu ever hold focus,
            // the usual messages work as well.
            WM_KEYDOWN => {
                let ptr = menu_ptr(hwnd);
                if !ptr.is_null() {
                    if let Some(key) = MenuKey::from_vk(wparam.0 as u32) {
                        (*ptr).key(key);
                    }
                }
                LRESULT(0)
            }
            // Capture stolen (dialog, Alt+Tab): clicks can no longer arrive, so
            // close instead of waiting for a cancel that never comes.
            WM_CAPTURECHANGED => {
                let ptr = menu_ptr(hwnd);
                if !ptr.is_null() {
                    (*ptr).done = true;
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Register the menu window class; a duplicate returns 0 and is ignored.
pub(super) fn register_menu_class() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        let hinst = GetModuleHandleW(None)?;
        let wc = WNDCLASSW {
            lpfnWndProc: Some(menu_proc),
            hInstance: HINSTANCE(hinst.0),
            lpszClassName: w!("NookSillMenuWindow"),
            // Same rule: a null class cursor shows the busy cursor.
            hCursor: nooksill_gpu::cursor::class_cursor(),
            hIcon: nooksill_gpu::app_icon().unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&raw const wc);
    }
    Ok(())
}

/// Reusable menu slot: window handle plus its own renderer.
///
/// The dock's renderer is sized to the bar while the menu is a different size;
/// `resize` rebuilds only the offscreen target and DIB, keeping the egui
/// context and wgpu pipelines.
pub(super) type MenuSlot = Option<(HWND, nooksill_gpu::frame::FrameRenderer)>;

/// Return the frost config for one panel, if enabled.
/// `frost::blur_rgba` clamps the radius again (1..12).
/// One switch for every frosted surface: the bar material decides.
///
/// The old per-surface switches (`UiFrost`, `LpFrost`, `MenuFrost`,
/// `GroupFrost`) and the `WidgetBlur` override are no longer read; the config
/// migration merges a custom `WidgetBlur` into `Blur`.
pub(super) fn frost_spec(cfg: &Config, corner_pt: f32) -> Option<FrostSpec> {
    frost_spec_scaled(cfg, corner_pt, 1.0)
}

/// Same as [`frost_spec`], with a 0..1 blur factor for one surface.
///
/// `MenuBlur` scales the radius before the capture; `1.0` is the global
/// `Blur`. Radius never drops below 1: zero would disable the blur entirely.
pub(super) fn frost_spec_scaled(cfg: &Config, corner_pt: f32, factor: f32) -> Option<FrostSpec> {
    if cfg.get_i32(Key::BgMode) != 2 {
        return None;
    }
    let base = cfg.get_i32(Key::Blur).max(0) as f32;
    let scaled = (base * factor.clamp(0.0, 1.0)).round().max(1.0) as u32;
    let radius = glass_backdrop::blur::clamp_radius(scaled);
    Some(FrostSpec { radius, corner_pt })
}

/// Menu background opacity (`MenuOp`, 20..100 -> 0.2..1.0).
pub(super) fn menu_opacity(cfg: &Config) -> f32 {
    cfg.get_i32(Key::MENU_OP).clamp(20, 100) as f32 / 100.0
}

/// Menu blur factor (`MenuBlur`, 0..100 -> 0..1).
pub(super) fn menu_blur(cfg: &Config) -> f32 {
    cfg.get_i32(Key::MENU_BLUR).clamp(0, 100) as f32 / 100.0
}

#[expect(
    clippy::too_many_arguments,
    reason = "argument group is the API boundary"
)]
pub(super) fn show_menu(
    gpu: &Gpu,
    slot: &mut MenuSlot,
    menu: Menu,
    cursor: (f32, f32),
    bounds: (f32, f32, f32, f32),
    dark: bool,
    ppp: f32,
    start: Instant,
    frost: Option<FrostSpec>,
    opacity: f32,
) -> Result<Option<MenuCmd>, Box<dyn std::error::Error>> {
    let (lw, lh) = menu.logical_size();
    // Round up: one missing pixel clips the rounded corner of the last row.
    let pw = (lw * ppp).ceil() as i32;
    let ph = (lh * ppp).ceil() as i32;
    let (lx, ly) = Menu::place(cursor, (lw, lh), bounds);
    let (px, py) = ((lx * ppp).round() as i32, (ly * ppp).round() as i32);

    // Lazy: build the window and renderer on first use, reuse afterwards. The
    // first open is slow (CJK fonts, wgpu pipelines); later opens just resize.
    if slot.is_none() {
        register_menu_class()?;
        let hinst = unsafe { GetModuleHandleW(None)? };
        // Renderer first: it is the step that can fail, and building it after
        // the window would leak one hidden HWND per retry.
        let renderer = nooksill_gpu::frame::FrameRenderer::new(gpu, pw as u32, ph as u32, ppp)?;
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("NookSillMenuWindow"),
                w!("NookSillMenu"),
                WS_POPUP,
                px,
                py,
                pw,
                ph,
                None,
                None,
                Some(HINSTANCE(hinst.0)),
                None,
            )?;
            *slot = Some((hwnd, renderer));
        }
    }

    // `Some` was just assigned above. `ok_or` rather than `expect`: a broken
    // invariant should error out, not abort the process.
    let Some((hwnd, renderer)) = slot.as_mut() else {
        return Err(nooksill_core::i18n::t("Menu window not initialised").into());
    };
    renderer.resize(gpu, pw as u32, ph as u32)?;
    // The slot is reused across opens; follow a DPI change so the frost
    // backdrop's UV scale matches the new monitor.
    if (renderer.pixels_per_point() - ppp).abs() > f32::EPSILON {
        renderer.set_pixels_per_point(ppp);
    }

    // Move and resize together: the height differs on every open.
    unsafe {
        let _ = SetWindowPos(*hwnd, Some(HWND_TOPMOST), px, py, pw, ph, SWP_NOACTIVATE);
    }

    if trace::geom() {
        eprintln!(
            "[menu] items={} labels={:?} logical=({lw},{lh}) physical=({pw},{ph}) at=({px},{py})",
            menu.entries.len(),
            menu.entries
                .iter()
                .map(|e| e.label.as_str())
                .collect::<Vec<_>>()
        );
    }
    // Position and size are set before the window shows, so a desktop capture
    // here cannot include the menu itself.
    if let Some(spec) = frost {
        spec.apply(renderer, *hwnd, ppp);
        // The grab thread keeps updating after show; exclude self or it
        // captures the menu.
        nooksill_gpu::frost::exclude_from_capture(*hwnd);
        renderer.start_live_frost(*hwnd, spec, ppp);
    } else {
        renderer.clear_frost();
        renderer.stop_live_frost();
    }
    let frost_on = renderer.frost_on();

    let mut state = Box::new(MenuWindow {
        menu,
        dark,
        done: false,
        cmd: None,
        ppp,
        wake: false,
        opacity,
    });
    unsafe {
        SetWindowLongPtrW(*hwnd, GWLP_USERDATA, (&raw mut *state) as isize);
        let _ = ShowWindow(*hwnd, SW_SHOWNA);
        SetCapture(*hwnd);
    }

    // The first frame is mandatory: the window was just re-shown and its
    // previous content is stale.
    let mut painted: Option<Option<usize>> = None;
    let mut msg = MSG::default();
    // Keyboard comes from here, not from the queue: the window never holds
    // focus. `reset` drops the press that opened the menu.
    let mut keys = MenuKeys::default();
    keys.reset();
    // A render error must still reach the cleanup below: `GWLP_USERDATA`
    // points at `state`, and leaving the window visible with a dangling
    // pointer turns the next mouse message into a use-after-free.
    let rendered = (|| -> Result<(), Box<dyn std::error::Error>> {
        loop {
            // Only this window's messages; dock input stays blocked while modal.
            while unsafe { PeekMessageW(&raw mut msg, Some(*hwnd), 0, 0, PM_REMOVE) }.as_bool() {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            // Polled every iteration. The low bit survives the wait below, so a
            // tap that goes down and up inside one `KEY_POLL_MS` timeout still
            // lands; the hover it changes is what the repaint test reads next.
            // The window never holds focus, so this cannot double up with the
            // `WM_KEYDOWN` fallback above.
            if let Some(key) = keys.poll() {
                state.key(key);
            }
            if state.done {
                break;
            }
            // Repaint only when the highlight changes; a live frost frame also
            // triggers one (`wake` is set by the window proc).
            if painted != Some(state.menu.hover) || state.wake {
                painted = Some(state.menu.hover);
                state.wake = false;
                let menu = &state.menu;
                let dark = state.dark;
                let opacity = state.opacity;
                renderer.render(
                    gpu,
                    raw_input(renderer.size(), ppp, start),
                    *hwnd,
                    (px, py),
                    |ui| menu.paint(ui, dark, frost_on, opacity),
                )?;
            }
            unsafe {
                MsgWaitForMultipleObjectsEx(None, KEY_POLL_MS, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
        Ok(())
    })();

    if trace::geom() {
        eprintln!("[menu] 关闭 cmd={:?}", state.cmd);
    }
    renderer.stop_live_frost();
    nooksill_gpu::frost::allow_capture(*hwnd);
    unsafe {
        if GetCapture() == *hwnd {
            let _ = ReleaseCapture();
        }
        SetWindowLongPtrW(*hwnd, GWLP_USERDATA, 0);
        let _ = ShowWindow(*hwnd, SW_HIDE);
    }
    renderer.release_dib();
    rendered?;
    Ok(state.cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nooksill_gpu::menu::MenuEntry;

    /// Menu of `n` entries, nothing hovered, still open.
    fn window(n: usize) -> MenuWindow {
        MenuWindow {
            menu: Menu {
                entries: (0..n)
                    .map(|_| MenuEntry::plain("x", MenuCmd::Settings))
                    .collect(),
                hover: None,
            },
            dark: false,
            done: false,
            cmd: None,
            ppp: 1.0,
            wake: false,
            opacity: 1.0,
        }
    }

    #[test]
    fn arrows_wrap_and_home_end_jump() {
        let mut w = window(3);
        // Nothing hovered: Down starts at the first entry, Up at the last.
        w.key(MenuKey::Down);
        assert_eq!(w.menu.hover, Some(0));
        w.key(MenuKey::Up);
        assert_eq!(w.menu.hover, Some(2));
        w.key(MenuKey::Down);
        assert_eq!(w.menu.hover, Some(0));
        w.key(MenuKey::End);
        assert_eq!(w.menu.hover, Some(2));
        w.key(MenuKey::Home);
        assert_eq!(w.menu.hover, Some(0));
        assert!(!w.done);
    }

    #[test]
    fn enter_accepts_only_the_hovered_entry() {
        let mut w = window(2);
        w.key(MenuKey::Accept);
        assert!(w.done);
        assert_eq!(w.cmd, None);

        let mut w = window(2);
        w.key(MenuKey::End);
        w.key(MenuKey::Accept);
        assert!(w.done);
        assert_eq!(w.cmd, Some(MenuCmd::Settings));
    }

    #[test]
    fn navigation_on_an_empty_menu_does_nothing() {
        let mut w = window(0);
        w.key(MenuKey::Up);
        w.key(MenuKey::Down);
        w.key(MenuKey::Home);
        w.key(MenuKey::End);
        assert_eq!(w.menu.hover, None);
        assert!(!w.done);
        w.key(MenuKey::Cancel);
        assert!(w.done);
    }

    #[test]
    fn vk_codes_map_to_actions() {
        assert_eq!(MenuKey::from_vk(0x1B), Some(MenuKey::Cancel));
        assert_eq!(MenuKey::from_vk(0x26), Some(MenuKey::Up));
        assert_eq!(MenuKey::from_vk(0x28), Some(MenuKey::Down));
        assert_eq!(MenuKey::from_vk(0x24), Some(MenuKey::Home));
        assert_eq!(MenuKey::from_vk(0x23), Some(MenuKey::End));
        assert_eq!(MenuKey::from_vk(0x0D), Some(MenuKey::Accept));
        assert_eq!(MenuKey::from_vk(0x41), None);
    }
}
