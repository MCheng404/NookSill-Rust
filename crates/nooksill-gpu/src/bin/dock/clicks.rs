//! Pointer, tray and menu command handling.

use super::menu_win::{frost_spec, frost_spec_scaled, menu_blur, menu_opacity, show_menu};
use super::misc::reserve_space;
use super::satellite::{ensure_launchpad, ensure_settings, tick_settings};
use super::*;

mod menu;

impl App {
    /// Open the launchpad; the menu entry and the `nooksill:launchpad` item
    /// share this path.
    pub(super) fn open_launchpad(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        // Extension switches live in the shared Config; the provider needs
        // them even when the settings window was never opened.
        nooksill_platform::hostlink::set_enabled(
            self.dock
                .cfg
                .get_i32(nooksill_core::config::Key::HOST_LINK_ENABLED)
                != 0,
        );
        nooksill_platform::hostlink::set_autoscan(
            self.dock
                .cfg
                .get_i32(nooksill_core::config::Key::HOST_LINK_AUTOSCAN)
                != 0,
        );
        // `WidgetTheme` decides the panels' theme; it need not match the bar's.
        let dark = self
            .dock
            .cfg
            .widget_is_dark(nooksill_platform::theme::is_dark());
        let gpu = self.gpu()?;
        let lw = ensure_launchpad(&gpu, &mut self.launchpad_slot, &self.paths, self.ppp, dark)?;
        // The window is reused across opens; follow a monitor or DPI change.
        lw.place_on_target(&gpu, self.ppp)?;
        // Grid size follows the config on every open; settings may have changed.
        lw.set_grid(
            self.dock.cfg.get_i32(Key::LP_COLS).max(3) as usize,
            self.dock.cfg.get_i32(Key::LP_ROWS).max(2) as usize,
        );
        // Official plugins may contribute automatic label colours by name.
        let rules = nooksill_platform::plugin::label_rules();
        lw.apply_color_rules(&rules);
        lw.open(frost_spec(&self.dock.cfg, 0.0));
        Ok(())
    }

    /// Handle a click. Runs in the main loop, not in the window proc:
    /// `ShellExecuteW` can block for tens of milliseconds.
    pub(super) fn step_click(&mut self) {
        let Some((i, force)) = self.dock.take_click() else {
            return;
        };
        if trace::geom() {
            eprintln!(
                "[click] 第 {i} 项 force={force} mouse={:?} slot_l={:?}",
                self.dock.mouse, self.dock.geom.slot_l
            );
        }
        // An item click switches apps, so panels step aside (the card path does
        // not come through here).
        self.hide_panels();
        // A mismatch between icon count and config must stay visible rather
        // than being swallowed.
        let Some(item) = self.item_at(i) else {
            eprintln!("点击了第 {i} 项，但配置里没有对应条目");
            return;
        };

        // Groups and notes are folders/panels, not programs to launch; without
        // these branches they fall into launch's `Unsupported` case.
        if item.kind == ItemKind::Group {
            self.open_group(i);
            self.dock.start_bounce(i);
            return;
        }
        if item.kind == ItemKind::Folder {
            // Per-folder view wins; Auto follows `FolderGrid` / `FolderFan`.
            // Both off keeps the historical "open in Explorer" click.
            let view = item.folder_view();
            let popup = match view {
                nooksill_core::item::FolderView::Grid => true,
                nooksill_core::item::FolderView::Arc => true,
                nooksill_core::item::FolderView::Auto => {
                    self.dock.cfg.get_i32(Key::FOLDER_GRID) != 0
                        || self.dock.cfg.get_i32(Key::FolderFan) != 0
                }
            };
            if popup {
                self.open_group(i);
                self.dock.start_bounce(i);
                return;
            }
        }
        if item.kind == ItemKind::Note {
            self.open_notes(Some(i));
            self.dock.start_bounce(i);
            return;
        }

        // Built-in entries are not files: `ShellExecute` fails on `nooksill:`
        // paths and the failure is invisible to the user.
        if let Some(kind) = nooksill_gpu::glyph::Builtin::from_path(&item.path) {
            match kind {
                nooksill_gpu::glyph::Builtin::Launchpad => {
                    if let Err(e) = self.open_launchpad() {
                        eprintln!("打开起动台失败：{e}");
                    }
                }
                nooksill_gpu::glyph::Builtin::Start => nooksill_platform::sysact::open_start(),
                // Unreachable: `ItemKind::Note` returned above. Kept as a
                // guard against future built-in path changes.
                nooksill_gpu::glyph::Builtin::Notes => self.open_notes(Some(i)),
                // Extension widgets carry the app id in their path; activating
                // through the manifest is the only supported click action.
                nooksill_gpu::glyph::Builtin::Extension => {
                    if let Some(id) = nooksill_platform::hostlink::id_from_path(&item.path) {
                        nooksill_gpu::worker::hostlink::submit(id, true, true);
                    }
                }
                // The remaining variants only pick fallback glyphs.
                _ => {}
            }
            self.dock.start_bounce(i);
            return;
        }

        // `force` (Shift+click or middle click) starts a new instance and also
        // skips activation, otherwise a second instance never opens.
        let toggle = self.dock.cfg.get_i32(Key::CLICK_TOGGLE) != 0;
        // Hand off to a worker: cold `ShellExecuteW` takes tens of milliseconds
        // and activation enumerates top-level windows.
        self.opener.submit(OpenJob {
            item: Box::new(item.clone()),
            force,
            toggle,
            browser: self.dock.cfg.get_i32(Key::BROWSER),
        });
        self.last_launch_ms = Some(self.now_ms());
        // Bounce only when an action really happened; failures stay still.
        self.dock.start_bounce(i);
    }

    /// Settings window. Non-modal: sliders must show live dock changes, so the
    /// message loop keeps running.
    pub(super) fn step_settings(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        // Snapshot before running the command: `ResetDefaults` also resets the
        // dock edge.
        let before = self.mount_key();

        // Taking the device here would create it on the very first round even
        // with no settings window: the argument is evaluated before
        // `tick_settings` can early-return (ADR-119).
        let (changed, cmd) = if self.settings_slot.is_some() {
            tick_settings(
                &self.gpu()?,
                &mut self.settings_slot,
                &mut self.dock,
                &self.raw,
            )?
        } else {
            (false, None)
        };
        // Drain background update results; the worker also wakes the settings
        // window itself.
        self.pump_update();
        let mut need_frame = false;

        if changed {
            // Language is the only config value read by the text lookup itself.
            let before = nooksill_core::i18n::language();
            nooksill_core::i18n::configure(
                &self.dock.cfg.language,
                nooksill_platform::locale::ui_language_id(),
            );
            if nooksill_core::i18n::language() != before {
                if let Some(sw) = &self.settings_slot {
                    sw.refresh_title();
                }
            }
            // Config is shared by the dock and the settings window; `update()`
            // recomputes geometry next frame, so only mark dirty and schedule
            // a save here.
            self.touch_cfg();
            need_frame = true;
            self.dock.mark_dirty();
            // `Notes` switch: add the note item immediately. Turning it off
            // never deletes, since the user may have added their own.
            if self.dock.cfg.notes && !self.raw.iter().any(|i| i.kind == ItemKind::Note) {
                self.raw.push(Item::new(
                    ItemKind::Note,
                    nooksill_core::i18n::t("Notes"),
                    "nooksill:notes",
                ));
                self.apply_item_change();
                self.status(nooksill_core::i18n::t("Notes icon added"));
            }
            if trace::geom() {
                eprintln!("[settings] 配置有改动，排定写盘");
            }
        }
        if let Some(cmd) = cmd {
            need_frame |= self.run_settings_cmd(cmd);
        }

        if self.mount_key() != before {
            // Dock edge, reservation or hide mode changed: AppBar must be
            // re-registered and the window re-placed. A size change (side
            // docks transpose lw/lh) is handled by the next `step_relayout`;
            // this frame is placed with the old size.
            self.dock.mode = self.dock.cfg.mode;
            self.reserved = reserve_space(
                &mut self.appbar,
                &self.dock.cfg,
                self.dock.mode,
                self.dock.reserve_thickness(),
                appbar::taskbar(),
            );
            self.reposition();
            if trace::geom() {
                eprintln!(
                    "[settings] 重挂 edge={:?} reserve={} mode={:?} -> pos=({},{}) reserved={:?}",
                    self.dock.cfg.edge,
                    self.dock.cfg.reserve,
                    self.dock.mode,
                    self.pos.0,
                    self.pos.1,
                    self.reserved
                );
            }
            need_frame = true;
        }

        Ok(need_frame)
    }

    /// The tuple that decides whether the window must be re-mounted.
    pub(super) fn mount_key(&self) -> (Edge, bool, DockMode) {
        (
            self.dock.cfg.edge,
            self.dock.cfg.reserve,
            self.dock.cfg.mode,
        )
    }

    /// Shows a menu built from explicit entries at the cursor.
    ///
    /// Used by the input-method widget; item menus keep their own path so the
    /// hit index is available to the commands.
    pub(super) fn popup_entries(
        &mut self,
        entries: Vec<nooksill_gpu::menu::MenuEntry>,
    ) -> Result<Option<MenuCmd>, Box<dyn std::error::Error>> {
        let Some(menu) = Menu::from_entries(entries) else {
            return Ok(None);
        };
        let mut pt = POINT::default();
        let _ = unsafe { GetCursorPos(&raw mut pt) };
        let cursor = (pt.x as f32 / self.ppp, pt.y as f32 / self.ppp);
        let w = self.work;
        let bounds = (
            w.left as f32 / self.ppp,
            w.top as f32 / self.ppp,
            w.right as f32 / self.ppp,
            w.bottom as f32 / self.ppp,
        );
        let dark = match self.dock.cfg.get_i32(Key::MENU_THEME) {
            0 => false,
            1 => true,
            _ => self.dock.cfg.dock_is_dark(theme::is_dark()),
        };
        nooksill_gpu::menu_hook::sync_background(
            if dark { 0x0021262B } else { 0x00F4F6F8 },
            self.hwnd,
        );
        show_menu(
            &self.gpu()?,
            &mut self.menu_slot,
            menu,
            cursor,
            bounds,
            dark,
            self.ppp,
            self.start,
            frost_spec_scaled(
                &self.dock.cfg,
                nooksill_gpu::menu::RADIUS,
                menu_blur(&self.dock.cfg),
            ),
            menu_opacity(&self.dock.cfg),
        )
    }
}
