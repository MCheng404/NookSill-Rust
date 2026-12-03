//! Hover preview orchestration for grouped app windows.
//!
//! The dock loop owns hover timing and dismissal. The Win32 popup only draws
//! thumbnails and reports picks; it never blocks the dock's message loop.

use nooksill_core::config::Key;
use nooksill_core::multiwindow::preview_windows;
use nooksill_platform::preview::{Placement, PreviewEvent};

use super::*;

const MAX_PREVIEW_WINDOWS: usize = 12;
/// Hover poll cadence, matching the upstream C Dock's `T_HOVER` timer.
const HOVER_POLL_MS: u32 = 40;
/// Grace for crossing the gap between the icon and the popup.
const BRIDGE_MS: u64 = 180;
/// Grow-from-icon animation duration.
const GROW_MS: u64 = 160;

impl App {
    /// Advance hover state, dwell timer and non-modal preview lifetime.
    pub(super) fn step_preview(&mut self) {
        for event in self.preview_host.drain() {
            match event {
                PreviewEvent::Pick(hwnd) => {
                    nooksill_platform::app_window::activate_window(hwnd);
                }
                PreviewEvent::Close(hwnd) => {
                    let _ = nooksill_platform::app_window::close_window(hwnd);
                }
            }
            self.dismiss_preview();
        }

        let hot = if self.dock.hover && self.dock.hot.is_some() && !self.dock_busy() {
            self.dock.hot
        } else {
            None
        };
        if self.preview_hot != hot {
            self.preview_hot = hot;
            self.preview_since = hot.map(|_| self.now_ms());
        }

        if let Some(item) = self.preview_item {
            self.tick_preview_grow();
            if !self.preview_host.is_open() {
                self.preview_item = None;
                self.preview_since = None;
                self.preview_left_at = None;
                self.clear_grow();
                return;
            }
            let in_preview = self.preview_host.contains_cursor();
            let on_item = hot == Some(item);
            if keep_preview(in_preview, on_item) {
                self.preview_left_at = None;
                return;
            }
            // Moving directly to another icon should arm that icon's dwell,
            // not swallow it behind the closing popup.
            if let Some(next) = hot.filter(|h| *h != item) {
                self.preview_host.close();
                self.preview_item = None;
                self.preview_left_at = None;
                self.clear_grow();
                self.preview_hot = Some(next);
                self.preview_since = Some(self.now_ms());
                return;
            }
            let now = self.now_ms();
            let left = *self.preview_left_at.get_or_insert(now);
            if now.saturating_sub(left) < BRIDGE_MS {
                return;
            }
            self.dismiss_preview();
            return;
        }

        if hot.is_none() || !self.dock.cfg.preview || self.dock.dragging().is_some() {
            self.preview_host.close();
            self.preview_since = None;
            self.preview_left_at = None;
            self.clear_grow();
            return;
        }
        let Some(since) = self.preview_since else {
            return;
        };
        let dwell = self.dock.cfg.get_i32(Key::PREVIEW_DELAY).clamp(0, 2000) as u64;
        if self.now_ms().saturating_sub(since) < dwell {
            return;
        }

        let Some(index) = hot else { return };
        let Some(item) = self.item_at(index) else {
            return;
        };
        let Some(exe) = nooksill_core::running::running_key(item) else {
            return;
        };
        let windows = nooksill_platform::app_window::running_windows()
            .remove(&exe)
            .unwrap_or_default();
        let refs: Vec<_> = windows
            .iter()
            .map(|w| nooksill_core::multiwindow::WindowRef {
                hwnd: w.hwnd,
                minimized: false,
                foreground: false,
            })
            .collect();
        let picked = preview_windows(&refs, MAX_PREVIEW_WINDOWS);
        if picked.is_empty() {
            self.preview_since = None;
            return;
        }
        let shown: Vec<_> = windows
            .into_iter()
            .filter(|w| picked.contains(&w.hwnd))
            .collect();
        let list_mode = self.dock.cfg.get_i32(Key::PREVIEW_MODE) != 0;
        let target = self.preview_place(index, shown.len(), list_mode);
        let icon = self.icon_screen_rect(index);
        let from = Placement {
            x: icon.left,
            y: icon.top,
            width: (icon.right - icon.left).max(1),
            height: (icon.bottom - icon.top).max(1),
        };
        if self
            .preview_host
            .open(&shown, from, list_mode, self.system_dark)
            .is_ok()
        {
            self.preview_item = Some(index);
            self.preview_from = Some(from);
            self.preview_to = Some(target);
            self.preview_anim_at = Some(self.now_ms());
        } else {
            self.preview_since = None;
        }
    }

    /// Grow the popup from the hovered icon toward its final placement.
    fn tick_preview_grow(&mut self) {
        let Some(start) = self.preview_anim_at else {
            return;
        };
        let (Some(from), Some(to)) = (self.preview_from, self.preview_to) else {
            self.clear_grow();
            return;
        };
        let t = (self.now_ms().saturating_sub(start) as f32 / GROW_MS as f32).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        self.preview_host.set_placement(lerp_place(from, to, eased));
        if t >= 1.0 {
            self.clear_grow();
        }
    }

    /// Drop grow-animation state without touching the popup.
    fn clear_grow(&mut self) {
        self.preview_anim_at = None;
        self.preview_from = None;
        self.preview_to = None;
    }

    /// Close after a pick or a real exit; block the same icon until hover moves.
    fn dismiss_preview(&mut self) {
        self.preview_host.close();
        self.preview_item = None;
        self.preview_since = None;
        self.preview_left_at = None;
        self.clear_grow();
    }

    /// Keep polling while hover or a popup is alive, like the upstream timer.
    pub(super) fn preview_wait_ms(&self) -> Option<u32> {
        if !self.dock.cfg.preview {
            return None;
        }
        if self.preview_item.is_some() {
            return Some(if self.preview_anim_at.is_some() {
                16
            } else {
                HOVER_POLL_MS
            });
        }
        if !self.dock.hover {
            return None;
        }
        let since = self.preview_since.unwrap_or(self.now_ms());
        let dwell = self.dock.cfg.get_i32(Key::PREVIEW_DELAY).clamp(0, 2000) as u64;
        Some(
            dwell_wait_ms(self.now_ms(), since, dwell)
                .unwrap_or(HOVER_POLL_MS)
                .max(1),
        )
    }

    /// Hovered icon rect in screen coordinates, including hover magnification.
    fn icon_screen_rect(&self, index: usize) -> LRect {
        let item = &self.dock.items[index];
        let sz = item.cur;
        let u = self.dock.geom.slot_l[index] + item.slide;
        let v = self.dock.geom.icon_bottom - sz - item.bounce_offset(self.dock.metrics.s);
        let (x, y, w, h) = layout::map_rect(
            self.dock.cfg.edge,
            u,
            v,
            sz,
            sz,
            self.dock.metrics.lh as f32,
        );
        LRect::new(
            self.pos.0 + x.round() as i32,
            self.pos.1 + y.round() as i32,
            self.pos.0 + (x + w).round() as i32,
            self.pos.1 + (y + h).round() as i32,
        )
    }

    /// Place the preview above (or beside) the hovered slot, inside the work area.
    fn preview_place(&self, index: usize, window_count: usize, list_mode: bool) -> Placement {
        let work_w = self.work.right - self.work.left - 24;
        let work_h = self.work.bottom - self.work.top - 24;
        let (width, height) = if list_mode {
            nooksill_platform::preview::list_fit(window_count.max(1), work_w, work_h)
        } else {
            let (cols, rows, cell_w, cell_h) =
                nooksill_platform::preview::grid_fit(window_count.max(1), work_w, work_h);
            (cols as i32 * cell_w, rows as i32 * cell_h)
        };
        let icon = self.icon_screen_rect(index);
        let (x, y) = match self.dock.cfg.edge {
            Edge::Bottom => (
                (icon.left + icon.right) as f32 / 2.0 - width as f32 / 2.0,
                icon.top as f32 - height as f32 - 10.0,
            ),
            Edge::Top => (
                (icon.left + icon.right) as f32 / 2.0 - width as f32 / 2.0,
                icon.bottom as f32 + 10.0,
            ),
            Edge::Left => (
                icon.right as f32 + 10.0,
                (icon.top + icon.bottom) as f32 / 2.0 - height as f32 / 2.0,
            ),
            Edge::Right => (
                icon.left as f32 - width as f32 - 10.0,
                (icon.top + icon.bottom) as f32 / 2.0 - height as f32 / 2.0,
            ),
        };
        clamp_place(
            Placement {
                x: x.round() as i32,
                y: y.round() as i32,
                width,
                height,
            },
            (
                self.work.left,
                self.work.top,
                self.work.right,
                self.work.bottom,
            ),
        )
    }
}

/// Interpolate a popup placement with an eased progress value.
fn lerp_place(from: Placement, to: Placement, t: f32) -> Placement {
    let mix = |a: i32, b: i32| (a as f32 + (b - a) as f32 * t).round() as i32;
    Placement {
        x: mix(from.x, to.x),
        y: mix(from.y, to.y),
        width: mix(from.width, to.width).max(1),
        height: mix(from.height, to.height).max(1),
    }
}

/// Upstream rule: survive in the popup or on the originating icon.
fn keep_preview(in_preview: bool, on_item: bool) -> bool {
    in_preview || on_item
}

/// Keep a popup fully inside the work area; a narrow monitor wins over size.
fn clamp_place(place: Placement, work: (i32, i32, i32, i32)) -> Placement {
    let (l, t, r, b) = work;
    let width = place.width.min((r - l).max(1));
    let height = place.height.min((b - t).max(1));
    Placement {
        x: place.x.clamp(l, r - width),
        y: place.y.clamp(t, b - height),
        width,
        height,
    }
}

/// Remaining dwell in milliseconds, saturated to `u32` for the wait API.
fn dwell_left_ms(now: u64, since: u64, dwell_ms: u64) -> u32 {
    let left = dwell_ms.saturating_sub(now.saturating_sub(since));
    u32::try_from(left).unwrap_or(u32::MAX)
}

/// Wait deadline only while the dwell is still pending.
fn dwell_wait_ms(now: u64, since: u64, dwell_ms: u64) -> Option<u32> {
    let left = dwell_left_ms(now, since, dwell_ms);
    (left > 0).then_some(left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grow_interpolates_endpoints() {
        let from = Placement {
            x: 0,
            y: 0,
            width: 80,
            height: 80,
        };
        let to = Placement {
            x: 100,
            y: 50,
            width: 480,
            height: 300,
        };
        assert_eq!(lerp_place(from, to, 0.0), from);
        assert_eq!(lerp_place(from, to, 1.0), to);
        let mid = lerp_place(from, to, 0.5);
        assert_eq!((mid.x, mid.y), (50, 25));
    }

    #[test]
    fn preview_survives_in_popup_or_on_origin_icon() {
        assert!(keep_preview(true, false));
        assert!(keep_preview(false, true));
        assert!(!keep_preview(false, false));
    }

    #[test]
    fn placement_stays_inside_the_work_area() {
        let p = clamp_place(
            Placement {
                x: 1900,
                y: -10,
                width: 600,
                height: 390,
            },
            (0, 0, 1920, 1080),
        );
        assert_eq!(p.x, 1320);
        assert_eq!(p.y, 0);
        let small = clamp_place(
            Placement {
                x: 0,
                y: 0,
                width: 600,
                height: 390,
            },
            (0, 0, 300, 80),
        );
        assert_eq!((small.width, small.height), (300, 80));
    }

    #[test]
    fn dwell_wait_expires() {
        assert_eq!(dwell_wait_ms(100, 0, 400), Some(300));
        assert_eq!(dwell_wait_ms(400, 0, 400), None);
    }
}
