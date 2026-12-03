//! Dragging the gap between the bar and the widget strip (`WDockGap`).

use super::*;

/// A gap drag in progress.
#[derive(Clone, Copy, Debug)]
pub(in crate::dock) struct GapDrag {
    /// Logical `u` at press.
    u0: f32,
    /// `WDockGap` at press, percent.
    pct0: i32,
}

impl Dock {
    /// Gap handle zone: the seam between the bar and the first widget.
    ///
    /// Horizontal docks only, like upstream: a vertical bar has no room for
    /// left/right arrows. Returns the handle centre in logical `u`.
    #[must_use]
    pub fn gap_zone(&self, u: f32, v: f32) -> Option<f32> {
        if !self.cfg.edge.is_horizontal() || self.metrics.widgets.len == 0 {
            return None;
        }
        let m = &self.metrics;
        let bar_l = self.geom.bar_l;
        let bar_r = bar_l + self.geom.bar_w;
        let (lo, hi) = if m.widgets.on_left {
            let last = m.widgets.len - 1;
            let left = m.widgets.left_of(last, bar_l, self.geom.bar_w, m.gap)?;
            let right = left + m.widgets.width_of(m.widgets.items[last]?.0)? as f32;
            (right + 3.0, bar_l - 3.0)
        } else {
            let left = m.widgets.left_of(0, bar_l, self.geom.bar_w, m.gap)?;
            (bar_r + 3.0, left - 3.0)
        };
        if hi - lo < 4.0 {
            return None;
        }
        if v < self.geom.bar_top || v > self.geom.bar_top + m.bar_h {
            return None;
        }
        if u < lo || u > hi {
            return None;
        }
        Some((lo + hi) / 2.0)
    }

    /// Starts a gap drag when the press lands in the zone.
    pub fn gap_press(&mut self, u: f32, v: f32) -> bool {
        if self.gap_zone(u, v).is_none() {
            return false;
        }
        self.cancel_drag();
        self.gap = Some(GapDrag {
            u0: u,
            pct0: self.cfg.get_i32(Key::W_DOCK_GAP),
        });
        self.mark_dirty();
        true
    }

    /// Updates the gap while dragging; marks the config dirty on change.
    pub fn gap_move(&mut self, u: f32) -> bool {
        let Some(drag) = self.gap else {
            return false;
        };
        let per_pct = ((self.metrics.gap + self.metrics.widgets.gap_extra) / 100.0).max(0.05);
        let sign = if self.metrics.widgets.on_left {
            -1.0
        } else {
            1.0
        };
        let delta = (u - drag.u0) * self.dpi as f32 / 96.0 * sign;
        let pct = (drag.pct0 + (delta / per_pct) as i32).clamp(20, 300);
        if pct != self.cfg.get_i32(Key::W_DOCK_GAP) {
            self.cfg.apply_i32(Key::W_DOCK_GAP, pct);
            self.gap_dirty = true;
            self.mark_dirty();
        }
        true
    }

    /// Ends a gap drag; returns whether one was active.
    pub fn gap_release(&mut self) -> bool {
        let was = self.gap.take().is_some();
        if was {
            self.mark_dirty();
        }
        was
    }

    /// Whether a gap drag is in progress.
    #[must_use]
    pub fn gap_dragging(&self) -> bool {
        self.gap.is_some()
    }

    /// Take the "gap changed" flag; the main loop persists it.
    pub fn take_gap_dirty(&mut self) -> bool {
        std::mem::take(&mut self.gap_dirty)
    }
}
