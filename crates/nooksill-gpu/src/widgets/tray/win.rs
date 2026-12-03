//! Window procedure and Win32 helpers for the tray panel.

use super::*;
use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;

pub(super) unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(hit) = crate::present::hit::nchittest(hwnd, msg, lparam) {
        return hit;
    }
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut TrayWindow;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `attach` stores the address of the pinned box's contents.
    let win = unsafe { &mut *ptr };
    if let Some(result) = win.on_message(msg, wparam, lparam) {
        return result;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

impl Drop for TrayWindow {
    fn drop(&mut self) {
        crate::widgets::framework::destroy_panel(&mut self.renderer, self.hwnd);
    }
}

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

pub(super) fn physical_size(
    ppp: f32,
    icons: &[TrayUiIcon],
    apps: &[TaskbarApp],
    layout: nooksill_core::config::TrayAppsLayout,
    plan: PanelPlan,
) -> (i32, i32) {
    let w = total_w_with(
        icons.len(),
        apps.len(),
        list_width(icons, apps),
        layout,
        plan,
    );
    let h = total_h(plan, layout);
    ((w * ppp).round() as i32, (h * ppp).round() as i32)
}

pub(super) fn client_pos(lparam: LPARAM, ppp: f32) -> (f32, f32) {
    let x = (lparam.0 & 0xffff) as u16 as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xffff) as u16 as i16 as f32;
    (x / ppp, y / ppp)
}

#[must_use]
pub fn is_tray_window(hwnd: HWND) -> bool {
    let mut buf = [0_u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    n > 0 && String::from_utf16_lossy(&buf[..n as usize]) == CLASS_NAME
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_follows_the_full_ladder() {
        for (count, rows, cols) in [
            (0, 1, 1),
            (1, 1, 1),
            (2, 1, 2),
            (3, 1, 3),
            (4, 2, 2),
            (5, 2, 3),
            (6, 2, 3),
            (7, 2, 4),
            (8, 2, 4),
            (9, 3, 3),
            (10, 3, 4),
            (12, 3, 4),
            (13, 4, 4),
            (16, 4, 4),
            (30, 4, 4),
        ] {
            assert_eq!(rows_for(count), rows, "rows for {count}");
            assert_eq!(columns_for(count), cols, "cols for {count}");
            assert_eq!(visible_count(count), rows * cols, "visible for {count}");
        }
        assert_eq!(visible_count(30), 16);
    }

    #[test]
    fn grid_width_and_height_follow_the_ladder() {
        assert_eq!(panel_w(1), MIN_PANEL_W);
        assert!(panel_w(2) > panel_w(1));
        assert!((panel_w(3) - PANEL_W).abs() < 0.01);
        assert_eq!(panel_w(4), panel_w(2));
        assert_eq!(panel_w(6), panel_w(3));
        assert!(panel_w(8) > panel_w(6));
        assert_eq!(panel_w(9), panel_w(3));
        assert_eq!(panel_h(1), panel_h(3));
        assert_eq!(panel_h(4), panel_h(8));
        assert!(panel_h(9) > panel_h(8));
        assert!(panel_h(13) > panel_h(9));
        assert_eq!(panel_h(30), panel_h(13));
    }

    #[test]
    fn shared_layout_metrics() {
        use nooksill_core::config::{TrayAppsLayout, TrayListOverflow};
        assert_eq!(item_count(3, 4), 7);
        assert_eq!(
            panel_plan(20, TrayAppsLayout::List, 16, TrayListOverflow::Scroll, 0).cells,
            16
        );
        assert_eq!(
            panel_plan(20, TrayAppsLayout::List, 0, TrayListOverflow::Scroll, 0).cells,
            20
        );
        assert_eq!(
            panel_plan(20, TrayAppsLayout::Grid, 16, TrayListOverflow::Scroll, 0).cells,
            MAX_GRID_ITEMS
        );
        let scroll = panel_plan(20, TrayAppsLayout::List, 16, TrayListOverflow::Scroll, 0);
        assert!(scroll.scrollable);
        let all = panel_plan(20, TrayAppsLayout::List, 0, TrayListOverflow::Scroll, 0);
        assert!(!all.scrollable);
        let columns = panel_plan(20, TrayAppsLayout::List, 6, TrayListOverflow::Columns, 0);
        assert_eq!(columns.cols, 4);
        assert!(!columns.scrollable);
        let auto = panel_plan(20, TrayAppsLayout::List, 0, TrayListOverflow::Scroll, 6);
        assert_eq!((auto.rows, auto.cols), (6, 4));
        assert_eq!(clamp_scroll(99, 20, scroll), 4);
        assert_eq!(item_columns(5, TrayAppsLayout::List), 1);
        assert_eq!(item_columns(5, TrayAppsLayout::Grid), 3);
        let list = panel_plan(7, TrayAppsLayout::List, 16, TrayListOverflow::Scroll, 0);
        let grid = panel_plan(7, TrayAppsLayout::Grid, 16, TrayListOverflow::Scroll, 0);
        assert_eq!(
            total_h(list, TrayAppsLayout::List),
            2.0 * PANEL_PAD + HEADER_H + 7.0 * LIST_ROW_H + FOOTER_H
        );
        assert!(total_h(list, TrayAppsLayout::List) > total_h(grid, TrayAppsLayout::Grid));
        assert_eq!(total_w(1, 5, TrayAppsLayout::List, list), PANEL_W);
        assert_eq!(total_w(1, 2, TrayAppsLayout::Grid, grid), panel_w(3));
    }

    #[test]
    fn list_width_grows_with_the_longest_label() {
        use nooksill_core::config::{TrayAppsLayout, TrayListOverflow};
        assert!(text_width("微信") < text_width("Clash Verge 2.5.10"));
        assert_eq!(
            text_width("Clash Verge\n系统代理: on"),
            text_width("Clash Verge")
        );
        assert_eq!(list_width(&[], &[]), MIN_PANEL_W);
        let plan = panel_plan(1, TrayAppsLayout::List, 0, TrayListOverflow::Scroll, 0);
        assert!(total_w_with(1, 0, 480.0, TrayAppsLayout::List, plan) > PANEL_W);
    }

    #[test]
    fn client_position_divides_by_scale() {
        assert_eq!(client_pos(LPARAM(0x0028_0014), 2.0), (10.0, 20.0));
    }
}
