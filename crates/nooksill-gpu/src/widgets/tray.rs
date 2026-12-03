//! System tray panel: a three-column grid of notification icons.
//!
//! The panel is self-contained: it never opens a Win32 system menu. Left
//! click sends the icon's registered callback; right click asks the dock to
//! show its own menu with process actions.

use std::collections::HashMap;
use std::pin::Pin;
use std::time::{Duration, Instant};

use crate::widgets::style::PanelStyle;
use egui::{Align2, Color32, FontId, Rect as EguiRect};
use nooksill_core::config::{Edge, TrayAppsLayout, TrayListOverflow};
use nooksill_platform::taskbar_apps::TaskbarApp;
use nooksill_platform::tray_ui::TrayUiIcon;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetWindowLongPtrW, RegisterClassW, SetWindowLongPtrW,
    GWLP_USERDATA, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::frame::FrameRenderer;
use crate::gpu::{Gpu, GpuError};

/// Window class name.
pub const CLASS_NAME: &str = "NookSillTrayPanel";

/// Base logical width: three columns at the default cell size.
pub const PANEL_W: f32 = 378.0;
/// Keep a one-column panel wide enough for the header and footer text.
const MIN_PANEL_W: f32 = 220.0;
const MAX_LIST_W: f32 = 720.0;
const PANEL_PAD: f32 = 10.0;
const HEADER_H: f32 = 8.0;
const FOOTER_H: f32 = 18.0;
const CELL_H: f32 = 76.0;
const GAP: f32 = 6.0;
const CELL_W: f32 = (PANEL_W - 2.0 * PANEL_PAD - 2.0 * GAP) / 3.0;
const LIST_ROW_H: f32 = 40.0;
const LIST_ICON: f32 = 24.0;
const MAX_LIST_ROWS: usize = 32;
const MAX_GRID_ITEMS: usize = 16;
const SCROLL_W: f32 = 6.0;

/// VK_ESCAPE.
const VK_ESCAPE: usize = 0x1B;

/// What the panel asks the dock to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCmd {
    /// Invoke one notification icon.
    Activate(usize),
    /// Open the self-drawn context menu for one icon.
    Menu(usize),
}

/// One hit target.
#[derive(Clone, Debug, Default)]
struct Hits {
    cells: Vec<(EguiRect, TrayCmd)>,
    scrollbar: Option<ScrollBar>,
}

#[derive(Clone, Copy, Debug)]
struct ScrollBar {
    track: EguiRect,
    thumb: EguiRect,
    max_first: usize,
}

impl Hits {
    fn at(&self, p: egui::Pos2) -> Option<TrayCmd> {
        self.cells
            .iter()
            .find_map(|(r, cmd)| r.contains(p).then_some(*cmd))
    }

    fn scrollbar_at(&self, p: egui::Pos2) -> Option<ScrollBar> {
        self.scrollbar
            .filter(|bar| bar.track.expand(4.0).contains(p))
    }
}

/// System tray popup window.
pub struct TrayWindow {
    hwnd: HWND,
    renderer: FrameRenderer,
    input: crate::input::Input,
    pos: (i32, i32),
    size: (i32, i32),
    /// Anchor used by `show_at`, kept so an async icon load can re-place the
    /// window after its row count changes the panel height.
    anchor: Option<((f32, f32, f32, f32), Edge)>,
    ppp: f32,
    dark: bool,
    apps_layout: TrayAppsLayout,
    list_rows: usize,
    list_overflow: TrayListOverflow,
    auto_rows: usize,
    scroll_row: usize,
    scroll_drag: bool,
    visible: bool,
    icons: Vec<TrayUiIcon>,
    apps: Vec<TaskbarApp>,
    textures: HashMap<usize, egui::TextureHandle>,
    hits: Hits,
    hover: Option<TrayCmd>,
    pending: Option<TrayCmd>,
    loading: bool,
    error: Option<String>,
    next_repaint: Instant,
}

impl std::fmt::Debug for TrayWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrayWindow")
            .field("hwnd", &(self.hwnd.0 as isize))
            .field("visible", &self.visible)
            .field("icons", &self.icons.len())
            .finish_non_exhaustive()
    }
}

/// Grid ladder: fill the smallest frame that fits, up to 4x4 with `+N`.
fn grid_for(count: usize) -> (usize, usize) {
    match count {
        0..=1 => (1, 1),
        2 => (1, 2),
        3 => (1, 3),
        4 => (2, 2),
        5..=6 => (2, 3),
        7..=8 => (2, 4),
        9 => (3, 3),
        10..=12 => (3, 4),
        _ => (4, 4),
    }
}

/// Logical columns for `count` icons.
#[must_use]
pub fn columns_for(count: usize) -> usize {
    grid_for(count).1
}

/// Logical rows for `count` icons.
fn rows_for(count: usize) -> usize {
    grid_for(count).0
}

/// Logical width for `count` icons.
#[must_use]
pub fn panel_w(count: usize) -> f32 {
    let cols = columns_for(count) as f32;
    MIN_PANEL_W.max(2.0 * PANEL_PAD + cols * CELL_W + (cols - 1.0) * GAP)
}

/// Logical height for `count` icons.
#[must_use]
pub fn panel_h(count: usize) -> f32 {
    PANEL_PAD + HEADER_H + rows_for(count) as f32 * CELL_H + FOOTER_H + PANEL_PAD
}

/// Number of icons actually painted.
#[must_use]
pub fn visible_count(count: usize) -> usize {
    let (rows, cols) = grid_for(count);
    rows * cols
}

/// One shared list or grid holds notification icons first, then app buttons.
#[must_use]
pub fn item_count(icons: usize, apps: usize) -> usize {
    icons + apps
}

/// Rows, columns and scroll state for the current panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelPlan {
    pub rows: usize,
    pub cols: usize,
    /// Cell count to paint; can be smaller than `rows * cols` in a partial column.
    pub cells: usize,
    pub scrollable: bool,
}

/// Plan a list/grid. `auto_rows` is the height budget for `TrayListRows = 0`;
/// `0` disables the budget.
#[must_use]
pub fn panel_plan(
    count: usize,
    layout: TrayAppsLayout,
    list_rows: usize,
    overflow: TrayListOverflow,
    auto_rows: usize,
) -> PanelPlan {
    if layout == TrayAppsLayout::Grid {
        let shown = count.min(MAX_GRID_ITEMS);
        let (rows, cols) = grid_for(shown);
        return PanelPlan {
            rows,
            cols,
            cells: shown,
            scrollable: false,
        };
    }
    let count = count.max(1);
    let rows = if list_rows == 0 {
        let budget = if auto_rows == 0 {
            count
        } else {
            auto_rows.max(1)
        };
        let rows = count.min(budget);
        return PanelPlan {
            rows,
            cols: count.div_ceil(rows),
            cells: count,
            scrollable: false,
        };
    } else {
        count.min(list_rows.clamp(1, MAX_LIST_ROWS))
    };
    match overflow {
        TrayListOverflow::Scroll => PanelPlan {
            rows,
            cols: 1,
            cells: rows,
            scrollable: count > rows,
        },
        TrayListOverflow::Columns => PanelPlan {
            rows,
            cols: count.div_ceil(rows),
            cells: count,
            scrollable: false,
        },
    }
}

/// First row after a scrollbar/wheel move, clamped to the last full page.
#[must_use]
pub fn clamp_scroll(first: usize, count: usize, plan: PanelPlan) -> usize {
    if !plan.scrollable {
        return 0;
    }
    first.min(count.saturating_sub(plan.rows))
}

/// Height budget for "all rows" mode: about three fifths of the work area.
#[must_use]
pub fn auto_list_rows(ppp: f32) -> usize {
    let work = nooksill_platform::display::target_work_area();
    let logical = work.height().max(1) as f32 / ppp.max(0.1);
    let usable = logical * 0.6 - 2.0 * PANEL_PAD - HEADER_H - FOOTER_H;
    (usable / LIST_ROW_H).floor().max(1.0) as usize
}

/// Columns for the shared panel.
#[must_use]
pub fn item_columns(count: usize, layout: TrayAppsLayout) -> usize {
    match layout {
        TrayAppsLayout::List => 1,
        TrayAppsLayout::Grid => columns_for(count.min(MAX_GRID_ITEMS)),
    }
}

/// Row height for the active layout.
#[must_use]
pub fn item_cell_h(layout: TrayAppsLayout) -> f32 {
    match layout {
        TrayAppsLayout::List => LIST_ROW_H,
        TrayAppsLayout::Grid => CELL_H,
    }
}

/// Approximate label width; CJK glyphs are about twice ASCII glyphs.
fn text_width(label: &str) -> f32 {
    first_line(label)
        .chars()
        .map(|c| if c.is_ascii() { 6.2 } else { 11.0 })
        .sum()
}

/// The list paints one line only, so width must ignore tooltip status lines.
fn first_line(label: &str) -> &str {
    label.lines().next().unwrap_or_default().trim()
}

/// List width from the longest visible label.
#[must_use]
pub fn list_width(icons: &[TrayUiIcon], apps: &[TaskbarApp]) -> f32 {
    let longest = icons
        .iter()
        .map(|icon| text_width(&icon.label))
        .chain(apps.iter().map(|app| text_width(app.display_label())))
        .fold(0.0_f32, f32::max);
    (2.0 * PANEL_PAD + LIST_ICON + 12.0 + longest + PANEL_PAD).clamp(MIN_PANEL_W, MAX_LIST_W)
}

/// Full logical width for the shared panel.
#[must_use]
pub fn total_w(icons: usize, apps: usize, layout: TrayAppsLayout, plan: PanelPlan) -> f32 {
    total_w_with(icons, apps, PANEL_W, layout, plan)
}

/// Full logical width with an explicit list width.
#[must_use]
pub fn total_w_with(
    icons: usize,
    apps: usize,
    list_w: f32,
    layout: TrayAppsLayout,
    plan: PanelPlan,
) -> f32 {
    let count = item_count(icons, apps);
    match layout {
        TrayAppsLayout::List => {
            plan.cols as f32 * list_w + (plan.cols.saturating_sub(1)) as f32 * GAP
        }
        TrayAppsLayout::Grid => panel_w(count.min(MAX_GRID_ITEMS)),
    }
}

/// Full logical height for the shared panel.
#[must_use]
pub fn total_h(plan: PanelPlan, layout: TrayAppsLayout) -> f32 {
    PANEL_PAD + HEADER_H + plan.rows as f32 * item_cell_h(layout) + FOOTER_H + PANEL_PAD
}

mod paint;
mod render;
mod win;

pub use self::win::is_tray_window;
