//! Main message loop and the per-frame layout/reorder steps it drives.

use super::drag::{reorder_bar, BarMove};
use super::misc::{reserve_space, work_rect};
use super::sys::{dump_geometry, pump};
use super::*;

impl App {
    /// Rebind the global hotkey when `[Hotkeys] Toggle` or its switch changes.
    ///
    /// A failed rebind rolls back inside `GlobalHotkey` and is logged once;
    /// marking it applied prevents retrying a taken combination every frame.
    /// The failure is also reported in the settings status bar, and
    /// `hotkey_conflict` remembers that the line is ours so a later success
    /// clears that message only and leaves an unrelated one alone.
    fn sync_global_hotkey(&mut self) {
        let want = (self.dock.cfg.hotkey_combo, self.dock.cfg.hotkey);
        if want == self.hotkey_applied {
            return;
        }
        // Keep the Launchpad hotkey alive for the process lifetime; it is
        // registered once at boot and unregistered on Drop.
        let _ = &self.launchpad_hotkey;
        let ok = self.global_hotkey.rebind(want.0, want.1);
        self.hotkey_applied = want;
        // Read before the slot is borrowed mutably.
        let was_conflict = self.hotkey_conflict;
        if let Some(sw) = self.settings_slot.as_mut() {
            if ok {
                sw.state.hotkey_error = false;
                sw.state.hotkey_conflict = false;
                if was_conflict {
                    sw.state.status.clear();
                }
            } else {
                sw.state.hotkey_error = true;
                sw.state.hotkey_conflict = true;
                sw.state.status = nooksill_core::i18n::fmt(
                    "Hotkey unavailable: {0}",
                    &[want.0.display().as_str()],
                );
            }
        }
        self.hotkey_conflict = !ok;
    }

    /// Follow `[Settings] Monitor` and display changes without a restart.
    ///
    /// Work area, DPI and the AppBar reservation are all per monitor, so all
    /// three are re-derived instead of staying at their boot values; the window
    /// itself is moved by `step_relayout`. A `WM_DISPLAYCHANGE` re-runs this
    /// even when the index did not change: resolution, scaling and a hot-plugged
    /// screen all invalidate the cached work area. Edge changes keep their own
    /// path (`mount_key`), which does not touch the work rect. Returns whether
    /// anything changed.
    fn sync_monitor(&mut self) -> bool {
        let epoch = self.dock.geom_epoch;
        let index = self.dock.cfg.monitor;
        if (index, epoch) == self.monitor_for {
            return false;
        }
        // A hot-plugged or unplugged screen leaves the index pointing at
        // nothing; clamp to the primary and keep the config consistent.
        let count = display::monitors().len();
        if index < 0 || index as usize >= count.max(1) {
            if trace::geom() {
                eprintln!("[monitor] 序号 {index} 越界（当前 {count} 台），改用主显示器");
            }
            self.dock.cfg.monitor = 0;
        }
        let index = self.dock.cfg.monitor;
        self.monitor_for = (index, epoch);
        let taskbar = appbar::taskbar();
        self.work = work_rect(&self.dock.cfg, taskbar);
        // `Dock` keeps its own copy for `calc_metrics`; a stale one lays the bar
        // out for the old screen.
        self.dock.work = self.work;
        // Panels that are not anchored to a card centre themselves here.
        display::set_target_work_area(self.work);
        let dpi = display::monitor_dpi(index);
        if dpi != self.dpi {
            self.dpi = dpi;
            self.ppp = dpi as f32 / 96.0;
            self.frame.set_pixels_per_point(self.ppp);
            // The small panels bake the scale in at creation; recreate them so
            // the next open matches the new monitor.
            self.drop_panels_keeping_state();
        }
        self.reserved = reserve_space(
            &mut self.appbar,
            &self.dock.cfg,
            self.dock.mode,
            self.dock.reserve_thickness(),
            taskbar,
        );
        // Sizes follow the DPI, so the layout has to run before the window is
        // moved; `step_relayout` covers both a resize and a pure move.
        self.dock.mark_dirty();
        if trace::geom() {
            eprintln!(
                "[monitor] index={index} dpi={} work=({},{},{},{})",
                self.dpi, self.work.left, self.work.top, self.work.right, self.work.bottom
            );
        }
        true
    }

    /// Steps the Dock below a desktop-partition panel or a foreign popup menu.
    ///
    /// Runs only when the foreground hook fired, so a steady desktop costs
    /// nothing. `RaiseAbove` is read from config on every check; the list is
    /// short and this path is rare.
    fn step_overlay(&mut self) {
        if !std::mem::take(&mut self.dock.overlay_check) && self.overlay_below.is_none() {
            return;
        }
        // Keep the hooks alive for the process lifetime; the field exists so
        // `Drop` can unregister them.
        let _watch = self.overlay.as_ref();
        let target = nooksill_platform::overlay::target(&self.dock.cfg.raise_above);
        let below = target.map(|h| h.0 as isize);
        if below == self.overlay_below {
            return;
        }
        // SAFETY: the Dock owns its window; lowering it below another window
        // does not move, resize or activate either one.
        unsafe {
            match target {
                Some(h) => {
                    let _ = SetWindowPos(
                        self.hwnd,
                        Some(h),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                None => {
                    let _ = SetWindowPos(
                        self.hwnd,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
        }
        self.overlay_below = below;
    }

    /// Whether the painted background needs a blurred backdrop.
    ///
    /// `fill=2` is the documented meaning of `BgMode::Frost`; anything else is
    /// a plain gradient and must not pay for a capture thread.
    fn frost_wanted(&self) -> bool {
        self.dock.cfg.frost_enabled()
    }

    /// Follow `fill` / `Blur` and present a frame per captured background.
    ///
    /// Two independent facts are tracked. `frost_excluded` is the screen
    /// capture affinity: the capture reads the desktop *behind* the window, so
    /// the window has to be excluded or the blur would feed on its own pixels
    /// and flatten into a wash. `frost_live` is the capture thread: it runs
    /// only while the bar is actually on screen, so a hidden or fullscreen
    /// dock neither wakes the loop nor grows the frame queue. Returns whether a
    /// new background is waiting, which is exactly when another present is due.
    fn step_frost(&mut self) -> bool {
        let wanted = self.frost_wanted();
        if wanted != self.frost_excluded {
            self.frost_excluded = wanted;
            if wanted {
                nooksill_gpu::frost::exclude_from_capture(self.hwnd);
            } else {
                // Hand the window back to screenshots the moment the blurred
                // background is gone; a stale layer would keep the bar
                // translucent over a frozen picture.
                self.frame.clear_frost();
                nooksill_gpu::frost::allow_capture(self.hwnd);
                self.dock.mark_dirty();
            }
        }
        let live = wanted && !self.fs_hidden && !self.dock.fully_hidden();
        if live != self.frost_live {
            self.frost_live = live;
            // The radius is set separately: dragging the slider must not
            // restart the thread on every frame.
            let spec = FrostSpec {
                radius: glass_backdrop::blur::clamp_radius(
                    self.dock.cfg.get_i32(Key::Blur).max(0) as u32
                ),
                // The bar rounds each piece itself (`dock::chrome`), so the
                // texture must stay square or the window corners would be cut.
                corner_pt: 0.0,
            };
            if live {
                self.frame.start_live_frost(self.hwnd, spec, self.ppp);
            } else {
                self.frame.stop_live_frost();
            }
            self.dock.mark_dirty();
            return true;
        }
        if live {
            self.frame.set_frost_spec(FrostSpec {
                radius: glass_backdrop::blur::clamp_radius(
                    self.dock.cfg.get_i32(Key::Blur).max(0) as u32
                ),
                corner_pt: 0.0,
            });
        }
        live && self.frame.frost_pending()
    }

    /// Message loop; returns only on `WM_QUIT`.
    ///
    /// Each step reports whether this round needs a frame. Order matters: the
    /// menu is modal and must sit after clicks but before settings; disk writes
    /// come after settings so this round's changes are already in `cfg`.
    pub(super) fn run(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let mut preload = self.dock.cfg.get_i32(Key::PRELOAD_PANELS) != 0;
        if preload {
            self.preload_panels();
        }
        let mut msg = MSG::default();
        loop {
            let mut need_frame = false;
            // Panel constructors take no Config; publish before any open this round.
            nooksill_gpu::widgets::framework::sync_prefs(&self.dock.cfg);
            // A settings edit changes the combination without a restart.
            self.sync_global_hotkey();
            // Turning preloading on takes effect at once; turning it off only
            // affects the next launch, since dropping live windows is disruptive.
            let want = self.dock.cfg.get_i32(Key::PRELOAD_PANELS) != 0;
            if want != preload {
                preload = want;
                if preload {
                    self.preload_panels();
                }
            }

            // 1. Drain the queue; one frame per message would jitter.
            match pump(&mut msg, self.hwnd) {
                // The caller flushes pending writes after this returns, so an
                // error exit saves too.
                Pumped::Quit => return Ok(()),
                Pumped::Frames => need_frame = true,
                // A worker wake only breaks the wait; the dirty flags below
                // decide whether to paint.
                Pumped::Wake | Pumped::Idle => {}
            }

            // 2. Monitor and edge from settings: refresh the work rect, DPI and
            //    AppBar reservation before the layout runs.
            need_frame |= self.sync_monitor();
            // 2.1 Stay below a desktop-partition panel or a foreign popup menu.
            self.step_overlay();
            // 2.5 Relayout. Both conditions are required: `dirty` (mouse
            //     enter/leave/press changed input state, so `hot` must be
            //     recomputed) and `anim` (the zoom curve is still running).
            need_frame |= self.step_layout();
            // 3. Window size and position follow the item count.
            need_frame |= self.step_relayout()?;
            // 3.5 A bar rebuild suspended during drag; runs before reorder so
            //     the new list takes part in hit tests and painting this frame.
            self.flush_items_stale();
            // 4. Sync drag reordering into the config copy; the write is debounced.
            self.step_reorder();
            // 4.5 Dragging a separator changed IconSize / ZoomSize: mark dirty
            //     for the same debounce window.
            if self.dock.take_sep_dirty() {
                self.touch_cfg();
            }
            // 4.6 Dragging the widget gap changed `WDockGap`; same debounce.
            if self.dock.take_gap_dirty() {
                self.touch_cfg();
            }
            // 5. Clicks launch on a worker; `ShellExecuteW` no longer blocks.
            self.step_click();
            // 5.5 Resting on a folder opens its popup after ~200 ms.
            need_frame |= self.step_folder_hover();
            // 6. Context menu (modal).
            need_frame |= self.step_menu()?;
            // 6.5 Tray clicks (its menu is modal too).
            need_frame |= self.step_tray()?;
            // 7. Settings window (non-modal).
            need_frame |= self.step_settings()?;
            // 7.5 A graphics change cannot be applied live, so it quits the
            //     loop here and `main` relaunches after App is dropped.
            self.step_gfx_restart();
            // 8. Worker results: icons, running state, occlusion. All
            //    `try_recv`, never blocking.
            need_frame |= self.step_icons();
            need_frame |= self.step_scan();
            // 8.2 Hover preview: modal popup owns its own loop once open.
            self.step_preview();
            // 8.5 Resource widget: per-second sampling and the detail panel.
            need_frame |= self.step_sysinfo();
            need_frame |= self.step_resmon()?;
            need_frame |= self.step_tray_panel()?;
            self.sync_cover_target();
            // 9. Disk writes, sent when the debounce expires; the write runs on
            //    another thread and needs no frame.
            self.step_disk();
            self.step_tool_save();
            // 10. Hide entirely while fullscreen.
            need_frame |= self.step_fullscreen();
            // 11. Auto-hide and smart hide.
            need_frame |= self.step_auto_hide();
            // 12. Dismiss panels on outside click (polls global keys, see `popup`).
            need_frame |= self.step_panel_dismiss();
            // 12.5 Group panel: render a frame and handle its action.
            need_frame |= self.step_group()?;
            // 12.6 Notes panel: render a frame and handle its action.
            need_frame |= self.step_notes()?;
            // 12.6 Dropped files become items.
            need_frame |= self.step_drop();
            // 12.7 Notice toast: keep drawing while alive (it fades out at the
            //      end), clear once expired.
            if self.dock.notice_active() {
                self.dock.mark_dirty();
                need_frame = true;
            } else {
                self.dock.expire_notice();
            }
            // 13. Smoke: paces itself (see `step_smoke`).
            need_frame |= self.step_smoke();
            // 13.5 Bar background: follow the fill/blur setting and present once
            //      per captured frame. A still desktop sends none, so this does
            //      not break the "zero frames while idle" promise.
            need_frame |= self.step_frost();
            // 13.6 CPU mode: give the device back once nothing has been open
            //      for a while. Runs after every panel step so nothing in this
            //      round still holds a dropped window.
            self.step_gpu_idle();
            // 13.6 Catch-up layout. Steps 6-12 (menu, settings, drops) can
            //      change the item list after this round's layout pass at 2,
            //      leaving `geom` one frame behind the items; painting and hit
            //      tests must not disagree. Running it here also gets the new
            //      window size in place before the frame is drawn.
            if self.dock.is_dirty() {
                self.dock.take_dirty();
                let dt = self.frame_dt_ms();
                self.dock.relayout_keep_anim(self.dpi, dt);
                need_frame = true;
                need_frame |= self.step_relayout()?;
            }
            // egui's own repaint deadline (hover, illusion, animations).
            need_frame |= !self.dock.fully_hidden() && !self.fs_hidden && self.frame.repaint_due();

            // 14. Present. While fully hidden, draw nothing: the content is
            //     offscreen and the smart-hide scanner still wakes the loop
            //     every 100 ms. `anim` is untouched, so the final collapse
            //     frame is still drawn.
            //
            //     One present per round. The settings window and the bar share
            //     this thread and one GPU queue, so a 10 ms bar frame painted
            //     between two drag frames is exactly the stutter this loop is
            //     allowed to avoid: while the settings window runs a continuous
            //     animation, the bar does not paint at all. It resumes the
            //     moment that animation ends, so its smoke only pauses while
            //     the user is dragging or hovering in the settings window.
            let settings_busy = self.settings_slot.as_ref().is_some_and(|sw| sw.animating());
            let dock_due = (need_frame || self.dock.anim) && !self.dock.fully_hidden();
            if dock_due && !(settings_busy && !self.dock.anim) {
                self.render()?;
            }
            self.wait(settings_busy && !self.dock.anim);
        }
    }

    /// Real interval since the previous frame, in milliseconds.
    ///
    /// Floor 0.1 ms so two frames in the same millisecond do not divide by zero;
    /// cap 100 ms so a breakpoint or system stall cannot finish an animation in
    /// one frame (`lerp_to` caps at 4 frames as well).
    pub(super) fn frame_dt_ms(&mut self) -> f32 {
        let now = Instant::now();
        let dt = now.duration_since(self.last_layout).as_secs_f32() * 1000.0;
        self.last_layout = now;
        dt.clamp(0.1, 100.0)
    }

    /// Raise the system timer to 1 ms while animating, restore it afterwards.
    ///
    /// `MsgWaitForMultipleObjects` rounds its timeout up to the system tick
    /// (~15.6 ms), so without this a 2 ms pacing has no effect and high-refresh
    /// animations stay at ~64 Hz. Only during animation or smoke: a permanent
    /// 1 ms tick raises idle power draw machine-wide.
    pub(super) fn set_timer_resolution(&mut self, want: bool) {
        if want == self.timer_raised {
            return;
        }
        unsafe {
            if want {
                windows::Win32::Media::timeBeginPeriod(1);
            } else {
                windows::Win32::Media::timeEndPeriod(1);
            }
        }
        self.timer_raised = want;
    }

    /// Advance one layout frame; returns whether a frame is due.
    pub(super) fn step_layout(&mut self) -> bool {
        // Unattended screenshots: `NOOKSILL_FAKE_MOUSE="u,v"` pins the cursor so
        // hover state is reproducible while a user may move the real one.
        if let Some((u, v)) = self.fake_mouse {
            self.dock.mouse = (u, v);
            self.dock.hover = true;
        }
        if !self.dock.take_dirty() && !self.dock.anim {
            return false;
        }
        let dt = self.frame_dt_ms();
        self.dock.update(self.dpi, dt);
        true
    }

    /// Config hot reload: a new item count changes the bar width, so window
    /// size and position both change.
    ///
    /// The offscreen texture and DIB must resize too, or `UpdateLayeredWindow`
    /// commits a stale bitmap and only the top-left part appears.
    pub(super) fn step_relayout(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        let (nw, nh) = self.dock.physical_size_i32();
        let resized = nw != self.size.0 || nh != self.size.1;
        if resized {
            self.size = (nw, nh);
            self.frame.resize(self.gpu.as_ref(), nw as u32, nh as u32)?;
        }
        // Switching monitor or edge keeps the size on a square bar, so the
        // origin has to be compared as well: a resize-only test would leave the
        // window on the old screen.
        if !resized && self.desired_origin() == self.pos {
            return Ok(false);
        }
        self.reposition();
        if trace::geom() {
            eprintln!(
                "[relayout] 窗口 -> ({},{}) {nw}x{nh}",
                self.pos.0, self.pos.1
            );
            // Slot positions follow the item count; report them for automation.
            dump_geometry(&self.dock, self.dpi);
        }
        Ok(true)
    }

    /// Sync drag reordering into the config copy.
    ///
    /// No disk write here: one drag produces several reorders and each full
    /// UTF-16 rewrite stutters, so mark dirty and let `DiskWriter` write. No
    /// extra frame either: `move_item` sets `moved`, and the next `update`
    /// animates into place and asks for a frame.
    pub(super) fn step_reorder(&mut self) {
        let mut cfg_moved = false;
        for (from, to) in self.dock.take_pending_moves() {
            // Pinned swaps and pinning a running app change the config; order
            // between running apps lives in `temp_keys` and is never persisted.
            match self.apply_bar_move(from, to) {
                BarMove::Pinned | BarMove::PinnedNow => cfg_moved = true,
                BarMove::Running | BarMove::None => {}
            }
        }
        // The flag must be taken every round or it accumulates; the write only
        // depends on whether the config really changed.
        let _bar_changed = self.dock.take_order_changed();
        // Dropping on a group merges, dropping outside the bar removes. Must run
        // after the reorder: positions may have changed, so `from` is current.
        if let Some(i) = self.dock.take_pending_remove() {
            if i < self.raw.len() && self.raw.len() > 1 {
                let name = self.raw[i].name.clone();
                self.raw.remove(i);
                // `apply_item_change` rebuilds `dock.items`; otherwise the
                // removed slot stays and clicks land on nothing.
                self.apply_item_change();
                self.status(nooksill_core::i18n::fmt(
                    "Removed {0} from the Dock",
                    &[name.to_string().as_str()],
                ));
                return;
            }
            // A transient running item is not in the config and cannot be
            // deleted, so it should return to the bar. Rebuilding beats leaving
            // a hole, which makes every later click miss.
            if i >= self.raw.len() {
                self.sync_items();
            }
        }
        if let Some((from, to)) = self.dock.take_pending_merge() {
            match group::merge_item(&mut self.raw, from, to) {
                Ok(()) => {
                    self.apply_item_change();
                    self.status(nooksill_core::i18n::t("Added to group"));
                    return;
                }
                Err(e) => {
                    // Dropping a running app on a group also lands here: it has
                    // no config entry. Rebuild to the config order.
                    if from >= self.raw.len() {
                        self.status(nooksill_core::i18n::t(
                            "A running app cannot be added to a group",
                        ));
                    } else {
                        self.status(nooksill_core::i18n::fmt(
                            "Could not group: {0}",
                            &[e.to_string().as_str()],
                        ));
                    }
                    self.sync_items();
                }
            }
        }
        if cfg_moved {
            self.touch_items();
        }
    }

    /// Apply one bar move to the config copy; a thin wrapper over
    /// [`reorder_bar`]. Returns where the move landed.
    pub(super) fn apply_bar_move(&mut self, from: usize, to: usize) -> BarMove {
        let moved = reorder_bar(
            &mut self.raw,
            &mut self.temps,
            &mut self.temp_keys,
            from,
            to,
        );
        if moved == BarMove::PinnedNow {
            // The pinned range grew, so drag bounds must follow now; `sync_items`
            // is suspended for the duration of the drag.
            self.dock.set_pinned(self.raw.len());
            self.status(nooksill_core::i18n::t("Pinned to Dock"));
        }
        if trace::geom() {
            eprintln!(
                "[reorder] {from}->{to} {moved:?} raw={} temps={}",
                self.raw.len(),
                self.temps.len()
            );
        }
        moved
    }

    /// Pin bar item `i` (a running app) into the config.
    ///
    /// Dragging into the pinned range also pins, but that is a gesture; the menu
    /// is the explicit entry, so the user need not guess where to drop.
    pub(super) fn pin_item(&mut self, i: usize) {
        let n = self.raw.len();
        if i < n || i >= n + self.temps.len() {
            return;
        }
        let k = i - n;
        let mut item = self.temps.remove(k);
        if k < self.temp_keys.len() {
            let _ = self.temp_keys.remove(k);
        }
        item.temp = false;
        item.running = true;
        let name = item.name.clone();
        // Append at the end of the pinned range: the "pinned first, running
        // after" invariant must hold or the order cannot be written back. The
        // icon jumps to the tail, but only when pinning from the menu.
        self.raw.push(item);
        self.apply_item_change();
        self.status(nooksill_core::i18n::fmt(
            "Pinned {0}",
            &[name.to_string().as_str()],
        ));
    }
}
