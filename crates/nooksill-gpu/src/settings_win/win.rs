//! Window procedure and Win32 class/geometry helpers.

use super::*;

use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTLEFT, HTRIGHT, HTTOP,
    HTTOPLEFT, HTTOPRIGHT, MINMAXINFO, WM_GETMINMAXINFO, WM_NCHITTEST,
};

pub(super) unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Non-layered frost modes hit-test the whole rect; give clear pixels back.
    if let Some(hit) = crate::present::hit::nchittest(hwnd, msg, lparam) {
        return hit;
    }
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut SettingsWindow;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: the pointer was stored by `attach` and points at the
    // `Box<SettingsWindow>` owned by the caller; the window procedure only
    // runs on the UI thread and never overlaps the main loop's render phase.
    let win = unsafe { &mut *ptr };
    // A `WS_EX_LAYERED` window has no system title bar or frame, so dragging
    // and resizing both come from our own `WM_NCHITTEST` answers.
    if msg == WM_NCHITTEST {
        let mut pt = POINT {
            x: i32::from((lparam.0 & 0xFFFF) as u16 as i16),
            y: i32::from(((lparam.0 >> 16) & 0xFFFF) as u16 as i16),
        };
        // SAFETY: `pt` is a live POINT owned by this frame.
        if unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool() {
            let mut rect = RECT::default();
            // SAFETY: `rect` is a live RECT owned by this frame.
            if unsafe { GetClientRect(hwnd, &mut rect) }.is_ok() {
                if caption_hit(pt.x, pt.y, rect.right, win.ppp) {
                    return LRESULT(HTCAPTION as isize);
                }
                if let Some(edge) = resize_hit(pt.x, pt.y, rect.right, rect.bottom, win.ppp) {
                    return LRESULT(edge);
                }
            }
        }
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if msg == WM_GETMINMAXINFO {
        // SAFETY: Win32 sends a writable MINMAXINFO for this message.
        let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
        info.ptMinTrackSize.x = MIN_SIZE.0;
        info.ptMinTrackSize.y = MIN_SIZE.1;
        return LRESULT(0);
    }
    if let Some(result) = win.on_message(msg, wparam, lparam) {
        return result;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Whether a client point on the top bar should start a window drag.
///
/// The search field and close icon are excluded, grown by a 4 px slop so a
/// click on their rim stays a click instead of turning into a drag.
pub(super) fn caption_hit(x: i32, y: i32, width: i32, ppp: f32) -> bool {
    let px = |v: f32| (v * ppp).round() as i32;
    let pad = px(nooksill_settings::SHELL_PAD);
    let bar_h = px(nooksill_settings::BAR_H);
    if y < pad || y >= pad + bar_h || x < 0 || x >= width {
        return false;
    }
    let slop = px(4.0);
    let mid_y = pad + bar_h / 2;
    let inside = |cx: i32, cy: i32, w: i32, h: i32| {
        (cx - w / 2 - slop..cx + w / 2 + slop).contains(&x)
            && (cy - h / 2 - slop..cy + h / 2 + slop).contains(&y)
    };
    // The search field is centered on the bar, the close icon hugs the shell's
    // right edge, both vertically centered.
    let search = (
        px(nooksill_settings::SEARCH_W),
        px(nooksill_settings::text_field::FIELD_H),
    );
    if inside(width / 2, mid_y, search.0, search.1) {
        return false;
    }
    let close = px(nooksill_settings::CLOSE_BTN);
    !inside(width - pad - close / 2, mid_y, close, close)
}

/// Width of the invisible resize strip along each edge, in physical pixels.
const RESIZE_EDGE: f32 = 6.0;

/// Which resize handle a client point grabs, if any.
pub(super) fn resize_hit(x: i32, y: i32, width: i32, height: i32, ppp: f32) -> Option<isize> {
    let d = (RESIZE_EDGE * ppp).round() as i32;
    let left = x < d;
    let right = x >= width - d;
    let top = y < d;
    let bottom = y >= height - d;
    let hit = match (left, right, top, bottom) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, _, _, _) => HTLEFT,
        (_, true, _, _) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ => return None,
    };
    Some(hit as isize)
}

/// Current client size in physical pixels, for the renderer to follow a drag.
pub(super) fn client_size(hwnd: HWND) -> Option<(u32, u32)> {
    let mut rect = RECT::default();
    // SAFETY: `rect` is a live RECT owned by this frame.
    if unsafe { GetClientRect(hwnd, &mut rect) }.is_err() {
        return None;
    }
    Some((
        rect.right.max(1).unsigned_abs(),
        rect.bottom.max(1).unsigned_abs(),
    ))
}

/// Whether to print diagnostics: the window message flow and the input
/// events handed to egui.
///
/// Off by default via the `NOOKSILL_SETTINGS_TRACE=1` environment variable:
/// this output arrives every frame and would drown out real error messages.
pub(super) fn trace() -> bool {
    std::env::var_os("NOOKSILL_SETTINGS_TRACE").is_some()
}

/// Whether to print the frame-rate line, once per 400 ms
/// (`NOOKSILL_SETTINGS_PERF=1`).
///
/// Separate from [`trace`] because the message trace logs every Win32 message,
/// which changes the very thing this measures.
pub(super) fn perf() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var_os("NOOKSILL_SETTINGS_PERF").is_some())
}

/// The window class name as a UTF-16 wide string.
///
/// The buffer must stay valid for the whole process lifetime. Encoding a
/// temporary `Vec<u16>` in `new` and passing it to `CreateWindowExW` is
/// wrong: the memory is freed once the call returns, and every later use of
/// the class name then dereferences freed heap.
pub(super) fn class_pcwstr() -> windows::core::PCWSTR {
    static BUF: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();
    let buf = BUF.get_or_init(|| {
        CLASS_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect()
    });
    windows::core::PCWSTR(buf.as_ptr())
}

/// Smallest size [`fit_size`] will produce, so a tiny work area cannot
/// collapse the window to nothing.
const MIN_SIZE: (i32, i32) = (640, 480);

/// Gap kept between the window and the work area edge, in physical pixels.
const WORK_MARGIN: i32 = 24;

/// Shrinks `want` to fit `work` (a `WORK_MARGIN` on each side), never below
/// [`MIN_SIZE`].
///
/// Pure so the clamp can be tested without a desktop: the window geometry is
/// otherwise only observable through `centered_on_target`.
fn fit_size(want: (i32, i32), work: (i32, i32)) -> (i32, i32) {
    let max = (
        (work.0 - WORK_MARGIN * 2).max(MIN_SIZE.0),
        (work.1 - WORK_MARGIN * 2).max(MIN_SIZE.1),
    );
    (
        want.0.clamp(MIN_SIZE.0, max.0),
        want.1.clamp(MIN_SIZE.1, max.1),
    )
}

/// Physical window size at `ppp`, fitted into the dock monitor's work area.
///
/// The window no longer keeps its 893x720 logical size: at 200% that is
/// 1786x1440 px, taller than a 1080p work area, and `centered_on_target` would
/// then return a negative origin. A narrower screen shrinks the window and the
/// pages scroll; `LOGICAL_SIZE` stays the reference size the screenshot uses.
pub(super) fn physical_size(ppp: f32) -> (i32, i32) {
    let want = (
        (LOGICAL_SIZE.0 * ppp).round() as i32,
        (LOGICAL_SIZE.1 * ppp).round() as i32,
    );
    let work = nooksill_platform::display::target_work_area();
    fit_size(want, (work.right - work.left, work.bottom - work.top))
}

/// Frame interval that continuous repaints are paced to: the display refresh.
///
/// egui's zero delay means "immediately", which on a 60 Hz panel would burn
/// several frames per shown one and starve the bar that shares this thread.
pub(super) fn repaint_cap(hwnd: HWND) -> Duration {
    Duration::from_millis(u64::from(crate::perf::vsync_interval_ms(hwnd)))
}

pub(super) fn client_pos(lparam: LPARAM, ppp: f32) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    (x / ppp, y / ppp)
}

pub(super) fn current_modifiers() -> egui::Modifiers {
    let down = |vk: u16| unsafe { (GetKeyState(i32::from(vk)) as u16 & 0x8000) != 0 };
    egui::Modifiers {
        alt: down(VK_MENU.0),
        ctrl: down(VK_CONTROL.0),
        shift: down(VK_SHIFT.0),
        mac_cmd: false,
        command: down(VK_CONTROL.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clamp keeps the width it can, shrinks the height it cannot, and
    /// never falls below the floor.
    #[test]
    fn fit_size_clamps_into_work_area() {
        // 200% on a 1080p work area: 1786x1440 becomes 1786x992.
        assert_eq!(fit_size((1786, 1440), (1920, 1040)), (1786, 992));
        // Both axes overflow: 24 px margin on each side.
        assert_eq!(fit_size((1786, 1440), (1280, 720)), (1232, 672));
        // A work area smaller than the floor still returns the floor.
        assert_eq!(fit_size((1786, 1440), (400, 300)), (640, 480));
        // A small request is raised to the floor.
        assert_eq!(fit_size((100, 100), (1920, 1040)), (640, 480));
    }

    /// The bar drags, its controls do not.
    #[test]
    fn top_bar_drags_around_the_controls() {
        // 893 px wide at 100%: bar spans y 18..74, center 46, search x 316..576.
        assert!(caption_hit(60, 40, 893, 1.0));
        assert!(!caption_hit(446, 46, 893, 1.0), "search field must click");
        assert!(!caption_hit(313, 46, 893, 1.0), "4 px slop around search");
        assert!(!caption_hit(861, 46, 893, 1.0), "close icon must click");
        assert!(!caption_hit(10, 10, 893, 1.0), "above the bar");
        assert!(!caption_hit(60, 80, 893, 1.0), "below the bar");
        // Same spot at 200%: everything doubles.
        assert!(caption_hit(120, 80, 1786, 2.0));
        assert!(!caption_hit(892, 92, 1786, 2.0), "search field at 200%");
    }

    /// Edge strip returns the matching handle; the centre stays client area.
    #[test]
    fn resize_edges_cover_all_eight_handles() {
        assert_eq!(resize_hit(0, 40, 893, 720, 1.0), Some(HTLEFT as isize));
        assert_eq!(resize_hit(892, 40, 893, 720, 1.0), Some(HTRIGHT as isize));
        assert_eq!(resize_hit(40, 0, 893, 720, 1.0), Some(HTTOP as isize));
        assert_eq!(resize_hit(40, 719, 893, 720, 1.0), Some(HTBOTTOM as isize));
        assert_eq!(resize_hit(0, 0, 893, 720, 1.0), Some(HTTOPLEFT as isize));
        assert_eq!(resize_hit(892, 0, 893, 720, 1.0), Some(HTTOPRIGHT as isize));
        assert_eq!(
            resize_hit(0, 719, 893, 720, 1.0),
            Some(HTBOTTOMLEFT as isize)
        );
        assert_eq!(
            resize_hit(892, 719, 893, 720, 1.0),
            Some(HTBOTTOMRIGHT as isize)
        );
        assert_eq!(resize_hit(40, 40, 893, 720, 1.0), None);
    }
}
