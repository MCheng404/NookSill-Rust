//! Tray panel actions: async refresh, invocation and the self-drawn menu.

use super::menu_win::{frost_spec_scaled, menu_blur, menu_opacity, show_menu};
use super::*;

/// Find the Shell notification icon owned by a taskbar application.
fn tray_icon_for_app<'a>(
    icons: &'a [nooksill_platform::tray_ui::TrayUiIcon],
    app: &nooksill_platform::taskbar_apps::TaskbarApp,
) -> Option<&'a nooksill_platform::tray_ui::TrayUiIcon> {
    if app.pid != 0 {
        if let Some(icon) = icons.iter().find(|icon| icon.pid == app.pid) {
            return Some(icon);
        }
    }
    let exe = app.exe.as_deref();
    icons.iter().find(|icon| {
        let exe_match = icon
            .exe
            .as_deref()
            .zip(exe)
            .is_some_and(|(path, app)| path.eq_ignore_ascii_case(app));
        let label = app.display_label();
        let label_match = icon.label.eq_ignore_ascii_case(label)
            || icon.label.to_lowercase().starts_with(&label.to_lowercase());
        exe_match || label_match
    })
}

/// A taskbar window already represented by a Shell notification icon.
///
/// The tray icon carries its callback data, so it is the better of the two
/// entries; the window copy would show a duplicate with no native menu.
fn tray_has_app(
    icons: &[nooksill_platform::tray_ui::TrayUiIcon],
    app: &nooksill_platform::taskbar_apps::TaskbarApp,
) -> bool {
    icons.iter().any(|icon| {
        let path = icon.exe.as_deref().zip(app.exe.as_deref());
        if path.is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)) {
            return true;
        }
        if path.is_some_and(|(a, b)| {
            std::path::Path::new(a)
                .file_name()
                .zip(std::path::Path::new(b).file_name())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        }) {
            return true;
        }
        if icon
            .aumid
            .as_deref()
            .zip(Some(app.aid.as_str()))
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            return true;
        }
        icon.label
            .lines()
            .next()
            .unwrap_or_default()
            .trim()
            .eq_ignore_ascii_case(app.display_label())
    })
}

/// WeChat's own tray menu exposes almost nothing; add useful shortcuts.
fn is_wechat(icon: &nooksill_platform::tray_ui::TrayUiIcon) -> bool {
    icon.label.eq_ignore_ascii_case("微信")
        || icon.label.to_lowercase().starts_with("wechat")
        || icon
            .exe
            .as_deref()
            .and_then(|path| std::path::Path::new(path).file_name())
            .is_some_and(|name| name.eq_ignore_ascii_case("Weixin.exe"))
}

/// Find the taskbar app matching a notification icon.
fn app_for_icon<'a>(
    apps: &'a [nooksill_platform::taskbar_apps::TaskbarApp],
    icon: &nooksill_platform::tray_ui::TrayUiIcon,
) -> Option<&'a nooksill_platform::taskbar_apps::TaskbarApp> {
    if let Some(exe) = icon.exe.as_deref() {
        if let Some(app) = apps.iter().find(|app| {
            app.exe
                .as_deref()
                .is_some_and(|path| path.eq_ignore_ascii_case(exe))
        }) {
            return Some(app);
        }
    }
    let label = icon.label.lines().next().unwrap_or_default().trim();
    apps.iter().find(|app| {
        let name = app.display_label().to_lowercase();
        let label = label.to_lowercase();
        name == label || name.contains(&label) || (!label.is_empty() && label.contains(&name))
    })
}

impl App {
    /// Start one cache read on a worker. The worker wakes the loop when done.
    pub(super) fn refresh_tray(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if self.tray_list.is_some() {
            return Ok(());
        }
        self.tray_auto_at = None;
        self.tray_list = Some(TrayLoader::spawn(self.hwnd)?);
        Ok(())
    }

    /// Coalesce a burst of registrations into one cache read 250 ms later.
    fn arm_tray_event(&mut self) {
        let soon = Instant::now() + Duration::from_millis(250);
        if self.tray_auto_at.is_none_or(|at| at > soon) {
            self.tray_auto_at = Some(soon);
        }
    }

    /// Drain the worker, repaint the panel and execute queued clicks.
    pub(super) fn step_tray_panel(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        let mut need_frame = false;
        let now = Instant::now();
        let layout = nooksill_core::config::TrayAppsLayout::from_code(
            self.dock
                .cfg
                .get_i32(nooksill_core::config::Key::TRAY_APPS_LAYOUT),
        );
        let list_rows = self
            .dock
            .cfg
            .get_i32(nooksill_core::config::Key::TRAY_LIST_ROWS)
            .max(0) as usize;
        let list_overflow = nooksill_core::config::TrayListOverflow::from_code(
            self.dock
                .cfg
                .get_i32(nooksill_core::config::Key::TRAY_LIST_OVERFLOW),
        );
        if let (Some(gpu), Some(win)) = (self.gpu.as_ref(), self.tray_slot.as_mut()) {
            win.set_apps_layout(gpu, layout);
            win.set_list_rows(gpu, list_rows);
            win.set_list_overflow(gpu, list_overflow);
        }
        let seq = nooksill_platform::tray_ui::cache::sequence();
        if seq != self.tray_seq {
            self.tray_seq = seq;
            self.arm_tray_event();
        }

        let open = self.tray_slot.as_ref().is_some_and(|w| w.visible());
        if open && self.tray_list.is_none() && self.tray_auto_at.is_some_and(|at| at <= now) {
            self.refresh_tray()?;
        }

        let result = self.tray_list.as_ref().and_then(TrayLoader::try_take);
        if let Some(result) = result {
            self.tray_list = None;
            let TrayList { icons, apps, error } = result;
            let apps: Vec<_> = apps
                .into_iter()
                .filter(|app| !tray_has_app(&icons, app))
                .collect();
            if let Some(gpu) = self.gpu.as_ref() {
                if let Some(win) = self.tray_slot.as_mut() {
                    win.set_data(gpu, icons, apps, error);
                }
            }
            // Slow fallback for cache files written by another user session.
            self.tray_auto_at = Some(Instant::now() + Duration::from_secs(15));
            need_frame = true;
        }

        let mut cmd = None;
        if let Some(win) = self.tray_slot.as_mut() {
            cmd = win.take_cmd();
            if win.due() {
                win.render(Self::panel_device(&self.gpu)?)?;
                need_frame = true;
            }
        }
        let Some(cmd) = cmd else {
            return Ok(need_frame);
        };
        match cmd {
            TrayCmd::Activate(index) => {
                let icon = self.tray_slot.as_ref().and_then(|w| w.icon(index)).cloned();
                let app = self.tray_slot.as_ref().and_then(|w| w.app(index)).cloned();
                let mut main_hwnd = app.as_ref().map_or(0, |app| app.hwnd);
                if main_hwnd == 0 {
                    main_hwnd = icon
                        .as_ref()
                        .and_then(|icon| {
                            self.tray_slot
                                .as_ref()
                                .and_then(|w| app_for_icon(w.apps(), icon))
                        })
                        .map_or(0, |app| app.hwnd);
                }
                if main_hwnd != 0 {
                    let _ = nooksill_platform::app_window::activate_window(main_hwnd);
                } else if let Some(icon) = icon.as_ref() {
                    // Callback first; older and 32-bit registrations may only
                    // expose the toolbar rect or a running window. None of
                    // these fallbacks starts a new process.
                    let _ = nooksill_platform::tray_ui::action::activate(icon);
                    if let Some(exe) = icon.exe.as_deref() {
                        if let Some(hwnd) = nooksill_platform::app_window::find_window_of(exe) {
                            let _ = nooksill_platform::app_window::activate_window(hwnd.0 as isize);
                        }
                    }
                }
                if let Some(win) = self.tray_slot.as_mut() {
                    win.hide();
                }
                need_frame = true;
            }
            TrayCmd::Menu(index) => {
                let app = self.tray_slot.as_ref().and_then(|w| w.app(index)).cloned();
                let tray_icon = app.as_ref().and_then(|app| {
                    self.tray_slot
                        .as_ref()
                        .and_then(|w| tray_icon_for_app(w.icons(), app))
                        .cloned()
                });
                let icon = self.tray_slot.as_ref().and_then(|w| w.icon(index)).cloned();
                let has_process = icon
                    .as_ref()
                    .is_some_and(|icon| icon.pid != 0 && icon.exe.is_some());
                let wechat = icon.as_ref().is_some_and(is_wechat);
                let mut menu = if app.is_some() {
                    Menu::taskbar_app(tray_icon.is_some())
                } else if wechat {
                    Menu::wechat_tray(has_process)
                } else {
                    Menu::tray_icon(has_process)
                };
                for entry in &mut menu.entries {
                    entry.cmd = match entry.cmd {
                        MenuCmd::TrayActivate(_) => MenuCmd::TrayActivate(index),
                        MenuCmd::TrayFolder(_) => MenuCmd::TrayFolder(index),
                        MenuCmd::TrayEnd(_) => MenuCmd::TrayEnd(index),
                        MenuCmd::TrayNative(_) => MenuCmd::TrayNative(index),
                        MenuCmd::WechatShow(_) => MenuCmd::WechatShow(index),
                        MenuCmd::WechatScreenshot(_) => MenuCmd::WechatScreenshot(index),
                        MenuCmd::TaskbarFocus(_) => MenuCmd::TaskbarFocus(index),
                        MenuCmd::TaskbarNative(_) => MenuCmd::TaskbarNative(index),
                        MenuCmd::TaskbarClose(_) => MenuCmd::TaskbarClose(index),
                        other => other,
                    };
                }
                let dark = match self.dock.cfg.get_i32(Key::MENU_THEME) {
                    0 => false,
                    1 => true,
                    _ => self.dock.cfg.dock_is_dark(theme::is_dark()),
                };
                nooksill_gpu::menu_hook::sync_background(
                    if dark { 0x0021262B } else { 0x00F4F6F8 },
                    self.hwnd,
                );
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
                let picked = match show_menu(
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
                        eprintln!("托盘菜单显示失败：{e}");
                        None
                    }
                };
                if let Some(cmd) = picked {
                    let icon = self.tray_slot.as_ref().and_then(|w| w.icon(index)).cloned();
                    match cmd {
                        MenuCmd::TrayActivate(_) => {
                            if let Some(icon) = icon {
                                let _ = nooksill_platform::tray_ui::action::activate(&icon);
                            }
                            if let Some(win) = self.tray_slot.as_mut() {
                                win.hide();
                            }
                        }
                        MenuCmd::TrayFolder(_) => {
                            if let Some(icon) = icon {
                                let _ = nooksill_platform::tray_ui::action::open_folder(&icon);
                            }
                            if let Some(win) = self.tray_slot.as_mut() {
                                win.hide();
                            }
                        }
                        MenuCmd::TrayEnd(_) => {
                            if let Some(icon) = icon {
                                let _ = nooksill_platform::tray_ui::action::terminate(&icon);
                            }
                            if let Some(win) = self.tray_slot.as_mut() {
                                win.hide();
                            }
                        }
                        MenuCmd::TrayNative(_) => {
                            if let Some(win) = self.tray_slot.as_mut() {
                                win.hide();
                            }
                            if let Some(icon) = icon {
                                let _ = nooksill_platform::tray_ui::action::context_menu(&icon);
                            }
                        }
                        MenuCmd::WechatShow(_) => {
                            let hwnd = icon
                                .as_ref()
                                .and_then(|icon| {
                                    self.tray_slot
                                        .as_ref()
                                        .and_then(|w| app_for_icon(w.apps(), icon))
                                })
                                .map_or(0, |app| app.hwnd);
                            if let Some(win) = self.tray_slot.as_mut() {
                                win.hide();
                            }
                            if hwnd != 0 {
                                let _ = nooksill_platform::app_window::activate_window(hwnd);
                            }
                        }
                        MenuCmd::WechatScreenshot(_) => {
                            if let Some(win) = self.tray_slot.as_mut() {
                                win.hide();
                            }
                            let _ = nooksill_platform::wechat::screenshot();
                        }
                        MenuCmd::TaskbarFocus(_) => {
                            if let Some(app) = app {
                                if app.hwnd != 0 {
                                    let _ =
                                        nooksill_platform::app_window::activate_window(app.hwnd);
                                }
                            }
                            if let Some(win) = self.tray_slot.as_mut() {
                                win.hide();
                            }
                        }
                        MenuCmd::TaskbarNative(_) => {
                            if let Some(win) = self.tray_slot.as_mut() {
                                win.hide();
                            }
                            if let Some(icon) = tray_icon {
                                let _ = nooksill_platform::tray_ui::action::context_menu(&icon);
                            }
                        }
                        MenuCmd::TaskbarClose(_) => {
                            if let Some(app) = app {
                                if app.hwnd != 0 {
                                    let _ = nooksill_platform::app_window::close_window(app.hwnd);
                                }
                            }
                            if let Some(win) = self.tray_slot.as_mut() {
                                win.hide();
                            }
                        }
                        _ => {}
                    }
                }
                self.dock.mark_dirty();
                need_frame = true;
            }
        }
        Ok(need_frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nooksill_platform::taskbar_apps::TaskbarApp;
    use nooksill_platform::tray_ui::TrayUiIcon;

    fn icon(label: &str, pid: u32, exe: &str) -> TrayUiIcon {
        TrayUiIcon {
            label: label.to_owned(),
            pid,
            exe: Some(exe.to_owned()),
            bitmap: None,
            owner_hwnd: 0,
            callback_id: 0,
            callback_message: 0,
            aumid: None,
            rect: (0, 0, 0, 0),
        }
    }

    fn app(pid: u32, exe: &str) -> TaskbarApp {
        TaskbarApp {
            aid: "Test.App".to_owned(),
            name: "Test - 1 个运行窗口".to_owned(),
            pid,
            hwnd: 0,
            exe: Some(exe.to_owned()),
            bitmap: None,
        }
    }

    #[test]
    fn taskbar_menu_finds_the_apps_tray_icon() {
        let icons = [
            icon("Other", 7, "C:\\Other.exe"),
            icon("Test", 42, "C:\\Test.exe"),
        ];
        assert_eq!(
            tray_icon_for_app(&icons, &app(42, "C:\\Wrong.exe")).map(|i| i.label.as_str()),
            Some("Test")
        );
        assert_eq!(
            tray_icon_for_app(&icons, &app(0, "c:\\test.exe")).map(|i| i.label.as_str()),
            Some("Test")
        );
        let mut uia_icon = icon("微信", 0, "");
        uia_icon.exe = None;
        let mut wechat = app(0, "");
        wechat.exe = None;
        wechat.name = "微信 - 1 个运行窗口".to_owned();
        assert_eq!(
            tray_icon_for_app(&[uia_icon], &wechat).map(|i| i.label.as_str()),
            Some("微信")
        );
        let mut missing = app(0, "C:\\Missing.exe");
        missing.name = "Missing - 1 个运行窗口".to_owned();
        assert!(tray_icon_for_app(&icons, &missing).is_none());
    }

    #[test]
    fn wechat_tray_menu_finds_its_window() {
        let wechat_icon = icon("微信", 0, "");
        assert!(is_wechat(&wechat_icon));
        assert!(!is_wechat(&icon("Steam", 0, "")));
        let mut wechat = app(0, "");
        wechat.name = "微信 - 1 个运行窗口".to_owned();
        wechat.hwnd = 42;
        assert_eq!(
            app_for_icon(&[wechat], &wechat_icon).map(|a| a.hwnd),
            Some(42)
        );
    }
}
