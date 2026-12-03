//! Pure layout and GDI painting for hover preview cells.

use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, Ellipse, FillRect, GetStockObject,
    LineTo, MoveToEx, SelectObject, SetBkMode, SetTextColor, DEFAULT_GUI_FONT, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER, HDC, HGDIOBJ, PS_SOLID, TRANSPARENT,
};

/// One preview cell.
#[derive(Clone, Debug)]
pub struct Cell {
    pub hwnd: isize,
    pub title: String,
    pub rect: RECT,
    pub close: RECT,
    pub thumb: Option<isize>,
}

/// Title strip height under each thumbnail, in physical pixels.
pub const TITLE_H: i32 = 24;
/// Header strip above each thumbnail, reserved for the close button.
pub const HEADER_H: i32 = 24;
/// Close button side, in physical pixels.
const CLOSE_SIDE: i32 = 18;
/// Row height for the window-title list, in physical pixels.
pub const LIST_ROW_H: i32 = 36;
/// Preferred width for the window-title list.
pub const LIST_W: i32 = 320;

/// Grid for `n` previews: columns and rows.
#[must_use]
pub fn grid(n: usize) -> (usize, usize) {
    let cols = if n <= 1 {
        1
    } else if n <= 4 {
        2
    } else {
        3
    };
    (cols, n.div_ceil(cols))
}

/// Preferred cell size for `n` previews, in physical pixels.
#[must_use]
pub fn cell_size(n: usize) -> (i32, i32) {
    match n {
        0..=1 => (480, 300),
        2..=4 => (360, 240),
        _ => (280, 180),
    }
}

/// Grid and cell size fitted to the available work area.
#[must_use]
pub fn fitted_grid(n: usize, max_w: i32, max_h: i32) -> (usize, usize, i32, i32) {
    let (cols, rows) = grid(n.max(1));
    let (cw, ch) = cell_size(n);
    let want_w = (cols as i32 * cw).max(1);
    let want_h = (rows as i32 * ch).max(1);
    let scale = (max_w.max(1) as f32 / want_w as f32)
        .min(max_h.max(1) as f32 / want_h as f32)
        .min(1.0);
    let w = (cw as f32 * scale).round().max(120.0) as i32;
    let h = (ch as f32 * scale).round().max(80.0) as i32;
    (cols, rows, w, h)
}

/// Window-list size fitted to the available work area.
#[must_use]
pub fn fitted_list(n: usize, max_w: i32, max_h: i32) -> (i32, i32) {
    let w = LIST_W.min(max_w.max(120));
    let rows = n.max(1) as i32;
    let h = (rows * LIST_ROW_H + 8).min(max_h.max(LIST_ROW_H + 8));
    (w, h)
}

/// Compute one cell rect. Pure so the layout is testable without a window.
#[must_use]
pub fn cell_rect(i: usize, n: usize, w: i32, h: i32, list_mode: bool) -> RECT {
    if list_mode {
        let row_h = h / n.max(1) as i32;
        return RECT {
            left: 0,
            top: i as i32 * row_h,
            right: w,
            bottom: (i + 1) as i32 * row_h,
        };
    }
    let (cols, rows) = grid(n.max(1));
    let cw = w / cols as i32;
    let ch = h / rows as i32;
    let (c, r) = (i % cols, i / cols);
    RECT {
        left: c as i32 * cw,
        top: r as i32 * ch,
        right: (c + 1) as i32 * cw,
        bottom: (r + 1) as i32 * ch,
    }
}

/// Close-button rect inside a cell.
#[must_use]
pub fn close_rect(cell: RECT, list_mode: bool) -> RECT {
    if list_mode {
        let cy = (cell.top + cell.bottom) / 2;
        RECT {
            left: cell.right - CLOSE_SIDE - 6,
            top: cy - CLOSE_SIDE / 2,
            right: cell.right - 6,
            bottom: cy + CLOSE_SIDE / 2,
        }
    } else {
        RECT {
            left: cell.right - CLOSE_SIDE - 2,
            top: cell.top + 2,
            right: cell.right - 2,
            bottom: cell.top + CLOSE_SIDE + 2,
        }
    }
}

/// Thumbnail destination inside a padded cell.
#[must_use]
pub fn thumb_rect(cell: RECT, list_mode: bool) -> RECT {
    if list_mode {
        cell
    } else {
        RECT {
            left: cell.left,
            top: (cell.top + HEADER_H + 2).min(cell.bottom),
            right: cell.right,
            bottom: (cell.bottom - TITLE_H - 2).max(cell.top + HEADER_H + 2),
        }
    }
}

/// Whether a point falls inside a rect.
#[must_use]
pub fn contains(rc: RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

/// Find the cell under a point.
#[must_use]
pub fn hit_cell(cells: &[Cell], x: i32, y: i32) -> Option<usize> {
    cells.iter().position(|c| contains(c.rect, x, y))
}

/// Find the close button under a point.
#[must_use]
pub fn hit_close(cells: &[Cell], x: i32, y: i32) -> Option<usize> {
    cells.iter().position(|c| contains(c.close, x, y))
}

/// Paint all cells: title band, hover state and close buttons.
pub fn paint_cells(
    hdc: HDC,
    cells: &[Cell],
    hot: Option<usize>,
    close_hot: Option<usize>,
    list_mode: bool,
    dark: bool,
) {
    let (bg, band, ink, hot_bg, close_bg) = if dark {
        (
            COLORREF(0x242426),
            COLORREF(0x1B1B1E),
            COLORREF(0xF5F5F7),
            COLORREF(0x3E404A),
            COLORREF(0xE84C46),
        )
    } else {
        (
            COLORREF(0xF3F3F6),
            COLORREF(0xE4E5EA),
            COLORREF(0x1C1E24),
            COLORREF(0xE2E6F0),
            COLORREF(0xD6403A),
        )
    };
    unsafe {
        let brush = CreateSolidBrush(bg);
        let _ = FillRect(
            hdc,
            &RECT {
                left: 0,
                top: 0,
                right: 4096,
                bottom: 4096,
            },
            brush,
        );
        let _ = DeleteObject(HGDIOBJ(brush.0));
        let old = SelectObject(hdc, GetStockObject(DEFAULT_GUI_FONT));
        let _ = SetBkMode(hdc, TRANSPARENT);
        let _ = SetTextColor(hdc, ink);
        for (i, cell) in cells.iter().enumerate() {
            if hot == Some(i) {
                let hb = CreateSolidBrush(hot_bg);
                let _ = FillRect(hdc, &cell.rect, hb);
                let _ = DeleteObject(HGDIOBJ(hb.0));
            }
            let mut text_rect = if list_mode {
                RECT {
                    left: cell.rect.left + 10,
                    top: cell.rect.top,
                    right: cell.close.left - 6,
                    bottom: cell.rect.bottom,
                }
            } else {
                let band_rect = RECT {
                    left: cell.rect.left,
                    top: (cell.rect.bottom - TITLE_H).max(cell.rect.top),
                    right: cell.rect.right,
                    bottom: cell.rect.bottom,
                };
                let band_brush = CreateSolidBrush(band);
                let _ = FillRect(hdc, &band_rect, band_brush);
                let _ = DeleteObject(HGDIOBJ(band_brush.0));
                RECT {
                    left: band_rect.left + 8,
                    top: band_rect.top,
                    right: band_rect.right - 8,
                    bottom: band_rect.bottom,
                }
            };
            if text_rect.right <= text_rect.left {
                text_rect.right = text_rect.left + 1;
            }
            let align = if list_mode { DT_LEFT } else { DT_CENTER };
            let flags = align | DT_VCENTER | DT_END_ELLIPSIS | DT_SINGLELINE;
            let mut text: Vec<u16> = cell.title.encode_utf16().collect();
            let _ = DrawTextW(hdc, &mut text, &mut text_rect, flags);
            paint_close(hdc, cell.close, close_hot == Some(i), close_bg, ink);
        }
        if !old.is_invalid() {
            let _ = SelectObject(hdc, old);
        }
    }
}

fn paint_close(hdc: HDC, rc: RECT, hot: bool, bg: COLORREF, ink: COLORREF) {
    unsafe {
        if hot {
            let brush = CreateSolidBrush(bg);
            let old_brush = SelectObject(hdc, HGDIOBJ(brush.0));
            let _ = Ellipse(hdc, rc.left, rc.top, rc.right, rc.bottom);
            if !old_brush.is_invalid() {
                let _ = SelectObject(hdc, old_brush);
            }
            let _ = DeleteObject(HGDIOBJ(brush.0));
        }
        let pen = CreatePen(PS_SOLID, 1, ink);
        let old = SelectObject(hdc, HGDIOBJ(pen.0));
        let cx = (rc.left + rc.right) / 2;
        let cy = (rc.top + rc.bottom) / 2;
        let d = 3;
        let _ = MoveToEx(hdc, cx - d, cy - d, None);
        let _ = LineTo(hdc, cx + d, cy + d);
        let _ = MoveToEx(hdc, cx + d, cy - d, None);
        let _ = LineTo(hdc, cx - d, cy + d);
        if !old.is_invalid() {
            let _ = SelectObject(hdc, old);
        }
        let _ = DeleteObject(HGDIOBJ(pen.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_cells_stack_in_one_column() {
        let a = cell_rect(0, 3, 300, 120, true);
        let c = cell_rect(2, 3, 300, 120, true);
        assert_eq!((a.left, a.right), (0, 300));
        assert_eq!(a.bottom, 40);
        assert_eq!((c.top, c.bottom), (80, 120));
    }

    #[test]
    fn close_button_stays_in_header() {
        let cell = RECT {
            left: 0,
            top: 0,
            right: 480,
            bottom: 300,
        };
        let close = close_rect(cell, false);
        assert!(close.bottom <= HEADER_H + 2);
        assert!(close.right <= cell.right);
    }

    #[test]
    fn thumbnail_area_leaves_header_and_title() {
        let cell = RECT {
            left: 0,
            top: 0,
            right: 480,
            bottom: 300,
        };
        let thumb = thumb_rect(cell, false);
        assert_eq!(thumb.top, HEADER_H + 2);
        assert_eq!(thumb.bottom, 300 - TITLE_H - 2);
    }
}
