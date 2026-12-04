//! Context menu: popup at the cursor and execution of the picked command.

use super::*;

impl App {
    /// Context menu. Modal: blocks until the user picks an entry or cancels.
    pub(crate) fn step_menu(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        let Some((u, v)) = self.dock.take_menu_request() else {
            return Ok(false);
        };
        let hit = self.dock.hit_at(u, v);
        let target = hit.and_then(|i| self.item_at(i));
        let running = target.is_some_and(|it| it.running);
        // Transient items (running but unpinned) get no structural commands:
        // they are not config, and those commands index into `raw`, so a
        // transient index would edit the wrong entry.
        let temp = hit.is_some_and(|i| i >= self.raw.len());
        // `MnAuto` / `MnAdd` / `MnNotes` decide which entries appear. Autostart
        // is read live from the registry because the user may have changed it
        // in Task Manager.
        // Enumerated on demand: the menu opens on a click, and one pass is a
        // few milliseconds. Cheaper than mirroring the scanner's state.
        // `running_windows()` is keyed by the resolved executable, not the
        // configured path: a `.lnk` item stores the shortcut in `path` and the
        // exe in `target`. `running_key` is the same mapping the scanner and
        // the launcher use, so the window list must go through it too.
        let windows = target
            .and_then(running::running_key)
            .and_then(|exe| nooksill_platform::app_window::running_windows().remove(&exe))
            .unwrap_or_default();
        let opts = nooksill_gpu::menu::MenuOpts {
            autostart: (self.dock.cfg.get_i32(Key::MN_AUTO) != 0).then(theme::get_autostart),
            add_items: self.dock.cfg.get_i32(Key::MN_ADD) != 0,
            notes: self.dock.cfg.get_i32(Key::MN_NOTES) != 0,
            windows,
        };
        let Some(menu) = Menu::build(target, running, temp, opts) else {
            return Ok(false);
        };

        // The cursor picks the popup point; the work area decides which way to
        // flip. Use the work area, not the full screen, so the menu never
        // covers the taskbar.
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
        // `MenuTheme`: 0 light, 1 dark, 2 follow the dock theme.
        let dark = match self.dock.cfg.get_i32(Key::MENU_THEME) {
            0 => false,
            1 => true,
            _ => self.dock.cfg.dock_is_dark(theme::is_dark()),
        };
        nooksill_gpu::menu_hook::sync_background(
            if dark { 0x0021262B } else { 0x00F4F6F8 },
            self.hwnd,
        );
        let cmd = match show_menu(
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
        ) {
            Ok(cmd) => cmd,
            Err(e) => {
                eprintln!("菜单显示失败：{e}");
                None
            }
        };

        if let Some(cmd) = cmd {
            if trace::geom() {
                eprintln!(
                    "[menu] 命中 hit={hit:?} name={:?} cmd={cmd:?}",
                    hit.and_then(|i| self.item_at(i)).map(|it| it.name.clone())
                );
            }
            if cmd == MenuCmd::Launchpad {
                self.open_launchpad()?;
            } else if cmd == MenuCmd::ToggleAutostart {
                // Same entry point as the settings page: read the value back,
                // since a policy-blocked write can still report success.
                let want = !theme::get_autostart();
                if theme::set_autostart(want) {
                    let real = theme::get_autostart();
                    if let Some(sw) = self.settings_slot.as_mut() {
                        sw.state.auto_start = real;
                    }
                    self.status(if real {
                        nooksill_core::i18n::t("Autostart enabled")
                    } else {
                        nooksill_core::i18n::t("Autostart disabled")
                    });
                }
            } else if matches!(cmd, MenuCmd::AddFile | MenuCmd::AddFolder) {
                // Reuse the settings path, which owns the file dialogs and
                // `apply_item_change`.
                let add = if cmd == MenuCmd::AddFile {
                    Command::AddFile
                } else {
                    Command::AddFolder
                };
                self.run_settings_cmd(add);
            } else if cmd == MenuCmd::NewGroup {
                self.new_group();
            } else if cmd == MenuCmd::NewFolder {
                self.new_folder();
            } else if cmd == MenuCmd::Notes {
                self.open_notes(None);
            } else if cmd == MenuCmd::Settings {
                // The settings window activates another HWND and needs `gpu`,
                // so it cannot live in `run_menu_cmd`. Effective scale comes
                // from the config so a scale change applies on the next open.
                let sw = ensure_settings(
                    &self.gpu()?,
                    &mut self.settings_slot,
                    &self.paths,
                    settings_win::effective_ppp(&self.dock.cfg, self.dpi),
                )?;
                // Re-read every time; the user may have changed it in Task Manager.
                sw.state.auto_start = theme::get_autostart();
                sw.show(frost_spec(&self.dock.cfg, 20.0));
            } else {
                self.run_menu_cmd(cmd, hit);
            }
        }

        // The dock did not repaint while the menu was up; force a frame and
        // drop the stale hover (the cursor is likely off the icon by now).
        self.dock.mark_dirty();
        self.dock.hover = false;
        self.dock.mouse = (-1.0, -1.0);
        Ok(true)
    }

    /// Execute a command picked from the context menu.
    pub(crate) fn run_menu_cmd(&mut self, cmd: MenuCmd, hit: Option<usize>) {
        match cmd {
            // Same path as a left click: activate if running, else launch.
            MenuCmd::Open => {
                let Some(item) = hit.and_then(|i| self.item_at(i)) else {
                    return;
                };
                if let Some(id) = nooksill_platform::hostlink::id_from_path(&item.path) {
                    nooksill_gpu::worker::hostlink::submit(id, true, true);
                    return;
                }
                let toggle = self.dock.cfg.get_i32(Key::CLICK_TOGGLE) != 0;
                self.opener.submit(OpenJob {
                    item: Box::new(item.clone()),
                    force: false,
                    toggle,
                    browser: self.dock.cfg.get_i32(Key::BROWSER),
                });
                self.last_launch_ms = Some(self.now_ms());
            }
            MenuCmd::OpenInExplorer => {
                if let Some(item) = hit.and_then(|i| self.item_at(i)) {
                    if let Err(e) = launch::open_folder(&item.path) {
                        eprintln!("打开文件夹「{}」失败：{e}", item.name);
                    }
                }
            }
            MenuCmd::QuitApp => {
                if let Some(exe) = hit
                    .and_then(|i| self.item_at(i))
                    .and_then(running::running_key)
                {
                    if !app_window::close_app(&exe) {
                        eprintln!("退出「{exe}」失败");
                    }
                }
            }
            MenuCmd::ExitDock => {
                // Normal exit path: `Drop` unregisters AppBar and releases the
                // single-instance lock.
                unsafe { PostQuitMessage(0) };
            }
            // Intercepted in `step_menu` before this point because they need
            // `gpu` or the registry; reaching here means the interception is
            // broken.
            MenuCmd::ToggleAutostart | MenuCmd::AddFile | MenuCmd::AddFolder => {
                eprintln!("`{cmd:?}` 走错了路径：它应当在主循环里被处理");
            }
            MenuCmd::Settings => {
                eprintln!("`Settings` 命令走错了路径：它应当在主循环里被处理");
            }
            MenuCmd::Launchpad => {
                eprintln!("`Launchpad` 命令走错了路径：它应当在主循环里被处理");
            }
            MenuCmd::AddSepAfter => {
                let Some(i) = hit else { return };
                if i >= self.raw.len() {
                    return;
                }
                self.raw
                    .insert(i + 1, Item::new(ItemKind::Separator, "", ""));
                self.apply_item_change();
            }
            MenuCmd::PinItem => {
                if let Some(i) = hit {
                    self.pin_item(i);
                }
            }
            MenuCmd::RemoveItem | MenuCmd::RemoveSep => {
                let Some(i) = hit else { return };
                if i >= self.raw.len() {
                    return;
                }
                // The last entry may not be removed: the dock would be empty
                // with nothing left to drag onto.
                if self.raw.len() <= 1 {
                    self.status(nooksill_core::i18n::t(
                        "This is the last item and cannot be removed.",
                    ));
                    return;
                }
                self.raw.remove(i);
                self.apply_item_change();
            }
            MenuCmd::Rename => {
                let Some(i) = hit else { return };
                let Some(item) = self.raw.get(i).cloned() else {
                    return;
                };
                self.rename_item(i, &item);
            }
            MenuCmd::Duplicate => {
                let Some(i) = hit else { return };
                let Some(item) = self.raw.get(i).cloned() else {
                    return;
                };
                let mut copy = item.clone();
                // The copy has no children, so a duplicated group stays empty
                // instead of becoming a group of groups.
                copy.kids.clear();
                self.raw.insert(i + 1, copy);
                self.apply_item_change();
                self.status(nooksill_core::i18n::fmt(
                    "Copied {0}",
                    &[item.name.to_string().as_str()],
                ));
            }
            MenuCmd::DissolveGroup => {
                let Some(i) = hit else { return };
                if i >= self.raw.len() {
                    return;
                }
                match group::dissolve_item(&mut self.raw, i) {
                    Ok(_) => {
                        self.apply_item_change();
                        self.status(nooksill_core::i18n::t(
                            "Group dissolved; children returned to the bar",
                        ));
                    }
                    Err(e) => self.status(nooksill_core::i18n::fmt(
                        "Could not dissolve: {0}",
                        &[e.to_string().as_str()],
                    )),
                }
            }
            MenuCmd::OpenGroup => {
                let Some(i) = hit else { return };
                self.open_group(i);
            }
            MenuCmd::ChangeIcon => {
                if let Some(i) = hit {
                    self.change_icon(i);
                }
            }
            MenuCmd::ResetIcon => {
                if let Some(i) = hit {
                    self.reset_icon(i);
                }
            }
            MenuCmd::ToggleDock => {
                eprintln!("`ToggleDock` 只该由托盘菜单走 `step_tray` 处理");
            }
            MenuCmd::Notes => {
                eprintln!("`Notes` 走错了路径：它应当在主循环里被处理");
            }
            MenuCmd::ActivateWindow(hwnd) => {
                // Focus rules can refuse this; nothing better to try.
                let _ = nooksill_platform::app_window::activate_window(hwnd);
            }
            MenuCmd::NewGroup | MenuCmd::NewFolder => {
                eprintln!("`{cmd:?}` 走错了路径：它应当在主循环里被处理");
            }
            MenuCmd::Ime(action) => match action {
                nooksill_gpu::menu::ImeCmd::Keyboard => nooksill_platform::ime::show_keyboard(),
                nooksill_gpu::menu::ImeCmd::Emoji => nooksill_platform::ime::show_emoji(),
                nooksill_gpu::menu::ImeCmd::Switch(hkl) => nooksill_platform::ime::switch_to(hkl),
            },
            MenuCmd::FolderSort(sort) => {
                if let Some(i) = hit {
                    let sort = match sort {
                        nooksill_gpu::menu::FolderSortCmd::Name => {
                            nooksill_core::item::FolderSort::Name
                        }
                        nooksill_gpu::menu::FolderSortCmd::Modified => {
                            nooksill_core::item::FolderSort::Modified
                        }
                        nooksill_gpu::menu::FolderSortCmd::Kind => {
                            nooksill_core::item::FolderSort::Kind
                        }
                    };
                    if let Some(it) = self.raw.get_mut(i) {
                        it.set_folder_sort(sort);
                    }
                    self.apply_item_change();
                }
            }
            MenuCmd::FolderAscending(asc) => {
                if let Some(i) = hit {
                    if let Some(it) = self.raw.get_mut(i) {
                        it.set_folder_asc(asc);
                    }
                    self.apply_item_change();
                }
            }
            MenuCmd::FolderView(view) => {
                if let Some(i) = hit {
                    let view = match view {
                        nooksill_gpu::menu::FolderViewCmd::Arc => {
                            nooksill_core::item::FolderView::Arc
                        }
                        nooksill_gpu::menu::FolderViewCmd::Grid => {
                            nooksill_core::item::FolderView::Grid
                        }
                    };
                    if let Some(it) = self.raw.get_mut(i) {
                        it.set_folder_view(view);
                    }
                    self.apply_item_change();
                    // Reopen so a panel on screen follows the new mode.
                    if self.group_index == Some(i) {
                        self.open_group(i);
                    }
                }
            }
            // Tray-panel commands are handled in `step_tray_panel`, which owns
            // the icon snapshot and the self-drawn menu.
            MenuCmd::TrayActivate(_)
            | MenuCmd::TrayFolder(_)
            | MenuCmd::TrayEnd(_)
            | MenuCmd::TrayNative(_)
            | MenuCmd::WechatShow(_)
            | MenuCmd::WechatScreenshot(_)
            | MenuCmd::TaskbarFocus(_)
            | MenuCmd::TaskbarNative(_)
            | MenuCmd::TaskbarClose(_) => {
                eprintln!("`{cmd:?}` 走错了路径：它应当由托盘面板处理");
            }
        }
    }
}
