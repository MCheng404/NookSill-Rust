//! Tray panel lifecycle, textures and message translation.

use super::win::{class_pcwstr, client_pos, physical_size, wndproc};
use super::*;
use crate::widgets::framework::{self, PanelKind};

impl TrayWindow {
    /// Creates the window (hidden).
    pub fn new(
        gpu: &Gpu,
        ppp: f32,
        dark: bool,
        apps_layout: nooksill_core::config::TrayAppsLayout,
        list_rows: usize,
        list_overflow: nooksill_core::config::TrayListOverflow,
    ) -> Result<Pin<Box<Self>>, GpuError> {
        let hinst =
            unsafe { GetModuleHandleW(None) }.map_err(|_| GpuError::Win32("GetModuleHandleW"))?;
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: windows::Win32::Foundation::HINSTANCE(hinst.0),
            lpszClassName: class_pcwstr(),
            hCursor: crate::cursor::class_cursor(),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&raw const wc);
        }

        let auto_rows = auto_list_rows(ppp);
        let plan = panel_plan(0, apps_layout, list_rows, list_overflow, auto_rows);
        let (pw, ph) = physical_size(ppp, &[], &[], apps_layout, plan);
        let title = windows::core::HSTRING::from(nooksill_core::i18n::t("System tray"));
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_pcwstr(),
                windows::core::PCWSTR(title.as_ptr()),
                WS_POPUP,
                0,
                0,
                pw,
                ph,
                None,
                None,
                Some(windows::Win32::Foundation::HINSTANCE(hinst.0)),
                None,
            )
        }
        .map_err(|_| GpuError::Win32("CreateWindowExW (tray panel)"))?;

        let lease = framework::WindowLease::new(hwnd);
        let renderer = FrameRenderer::new(gpu, pw as u32, ph as u32, ppp)?;
        let hwnd = lease.defuse();
        let mut win = Box::pin(Self {
            hwnd,
            renderer,
            input: crate::input::Input::default(),
            pos: (0, 0),
            size: (pw, ph),
            anchor: None,
            ppp,
            dark,
            apps_layout,
            list_rows,
            list_overflow,
            auto_rows,
            scroll_row: 0,
            scroll_drag: false,
            visible: false,
            icons: Vec::new(),
            apps: Vec::new(),
            textures: HashMap::new(),
            hits: Hits::default(),
            hover: None,
            pending: None,
            loading: true,
            error: None,
            next_repaint: Instant::now(),
        });
        win.attach();
        Ok(win)
    }

    fn attach(&mut self) {
        unsafe {
            SetWindowLongPtrW(
                self.hwnd,
                GWLP_USERDATA,
                std::ptr::from_mut::<Self>(self) as isize,
            );
        }
    }

    #[must_use]
    pub const fn hwnd(&self) -> HWND {
        self.hwnd
    }

    #[must_use]
    pub const fn visible(&self) -> bool {
        self.visible
    }

    /// Replace the snapshot; textures are uploaded inside the next frame.
    pub fn set_data(
        &mut self,
        gpu: &Gpu,
        icons: Vec<TrayUiIcon>,
        apps: Vec<TaskbarApp>,
        error: Option<String>,
    ) {
        // `load_texture` queues a delta claimed by the next `Context::run`.
        // Calling it here would leave an unapplied delta and drop the icon
        // before any frame sees it (same rule as the launchpad and group
        // panels).
        self.textures.clear();
        self.icons = icons;
        self.apps = apps;
        self.error = error;
        self.loading = false;
        self.auto_rows = auto_list_rows(self.ppp);
        self.scroll_row = 0;
        self.next_repaint = Instant::now();
        let plan = panel_plan(
            item_count(self.icons.len(), self.apps.len()),
            self.apps_layout,
            self.list_rows,
            self.list_overflow,
            self.auto_rows,
        );
        let (pw, ph) = physical_size(self.ppp, &self.icons, &self.apps, self.apps_layout, plan);
        if (pw, ph) != self.size && self.renderer.resize(gpu, pw as u32, ph as u32).is_ok() {
            self.size = (pw, ph);
            // The window was placed with the one-row loading size. Resizing
            // only the renderer would clip three rows into that old rect.
            if self.visible {
                if let Some((anchor, edge)) = self.anchor {
                    let (x, y) = framework::show_panel(
                        &mut self.renderer,
                        self.hwnd,
                        PanelKind::Tray,
                        (pw, ph),
                        Some(anchor),
                        edge,
                        self.ppp,
                    );
                    self.pos = (x, y);
                }
            }
        }
    }

    /// Apply a settings change without recreating the panel.
    pub fn set_apps_layout(&mut self, gpu: &Gpu, layout: nooksill_core::config::TrayAppsLayout) {
        if layout == self.apps_layout {
            return;
        }
        self.apps_layout = layout;
        self.scroll_row = 0;
        let plan = panel_plan(
            item_count(self.icons.len(), self.apps.len()),
            layout,
            self.list_rows,
            self.list_overflow,
            self.auto_rows,
        );
        let (pw, ph) = physical_size(self.ppp, &self.icons, &self.apps, layout, plan);
        if (pw, ph) != self.size && self.renderer.resize(gpu, pw as u32, ph as u32).is_ok() {
            self.size = (pw, ph);
            if self.visible {
                if let Some((anchor, edge)) = self.anchor {
                    let (x, y) = framework::show_panel(
                        &mut self.renderer,
                        self.hwnd,
                        PanelKind::Tray,
                        (pw, ph),
                        Some(anchor),
                        edge,
                        self.ppp,
                    );
                    self.pos = (x, y);
                }
            }
        }
        self.next_repaint = Instant::now();
    }

    /// Apply a list row limit without recreating the panel.
    pub fn set_list_rows(&mut self, gpu: &Gpu, rows: usize) {
        let rows = rows.min(32);
        if rows == self.list_rows {
            return;
        }
        self.list_rows = rows;
        self.scroll_row = 0;
        let plan = panel_plan(
            item_count(self.icons.len(), self.apps.len()),
            self.apps_layout,
            self.list_rows,
            self.list_overflow,
            self.auto_rows,
        );
        let (pw, ph) = physical_size(self.ppp, &self.icons, &self.apps, self.apps_layout, plan);
        if (pw, ph) != self.size && self.renderer.resize(gpu, pw as u32, ph as u32).is_ok() {
            self.size = (pw, ph);
            if self.visible {
                if let Some((anchor, edge)) = self.anchor {
                    let (x, y) = framework::show_panel(
                        &mut self.renderer,
                        self.hwnd,
                        PanelKind::Tray,
                        (pw, ph),
                        Some(anchor),
                        edge,
                        self.ppp,
                    );
                    self.pos = (x, y);
                }
            }
        }
        self.next_repaint = Instant::now();
    }

    /// Apply a list overflow mode without recreating the panel.
    pub fn set_list_overflow(
        &mut self,
        gpu: &Gpu,
        overflow: nooksill_core::config::TrayListOverflow,
    ) {
        if overflow == self.list_overflow {
            return;
        }
        self.list_overflow = overflow;
        self.scroll_row = 0;
        let plan = panel_plan(
            item_count(self.icons.len(), self.apps.len()),
            self.apps_layout,
            self.list_rows,
            self.list_overflow,
            self.auto_rows,
        );
        let (pw, ph) = physical_size(self.ppp, &self.icons, &self.apps, self.apps_layout, plan);
        if (pw, ph) != self.size && self.renderer.resize(gpu, pw as u32, ph as u32).is_ok() {
            self.size = (pw, ph);
            if self.visible {
                if let Some((anchor, edge)) = self.anchor {
                    let (x, y) = framework::show_panel(
                        &mut self.renderer,
                        self.hwnd,
                        PanelKind::Tray,
                        (pw, ph),
                        Some(anchor),
                        edge,
                        self.ppp,
                    );
                    self.pos = (x, y);
                }
            }
        }
        self.next_repaint = Instant::now();
    }

    /// Mark a refresh as pending and paint the loading state.
    pub fn set_loading(&mut self) {
        self.loading = true;
        self.error = None;
        self.scroll_row = 0;
        self.next_repaint = Instant::now();
    }

    pub fn show_at(&mut self, anchor: (f32, f32, f32, f32), edge: Edge) {
        self.anchor = Some((anchor, edge));
        let (pw, ph) = self.size;
        let (x, y) = framework::show_panel(
            &mut self.renderer,
            self.hwnd,
            PanelKind::Tray,
            (pw, ph),
            Some(anchor),
            edge,
            self.ppp,
        );
        self.pos = (x, y);
        self.visible = true;
        self.next_repaint = Instant::now();
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        framework::hide_panel(&mut self.renderer, self.hwnd);
    }

    #[must_use]
    pub fn due(&mut self) -> bool {
        self.visible && (self.next_repaint <= Instant::now() || self.renderer.frost_pending())
    }

    pub fn set_dark(&mut self, dark: bool) -> bool {
        if self.dark == dark {
            return false;
        }
        self.dark = dark;
        self.next_repaint = Instant::now();
        true
    }

    #[must_use]
    pub fn take_cmd(&mut self) -> Option<TrayCmd> {
        self.pending.take()
    }

    #[must_use]
    pub fn icon(&self, index: usize) -> Option<&TrayUiIcon> {
        self.icons.get(index)
    }

    #[must_use]
    pub fn icons(&self) -> &[TrayUiIcon] {
        &self.icons
    }

    #[must_use]
    pub fn apps(&self) -> &[TaskbarApp] {
        &self.apps
    }

    #[must_use]
    pub fn app(&self, index: usize) -> Option<&TaskbarApp> {
        self.apps
            .get(index.checked_sub(item_count(self.icons.len(), 0))?)
    }

    pub fn render(&mut self, gpu: &Gpu) -> Result<(), GpuError> {
        let pos = self.pos;
        let hwnd = self.hwnd;
        let dark = self.dark;
        let loading = self.loading;
        let error = self.error.clone();
        let backdrop = self.renderer.frost_backdrop();
        let icons = self.icons.clone();
        let apps = self.apps.clone();
        let apps_layout = self.apps_layout;
        let list_rows = self.list_rows;
        let plan = panel_plan(
            item_count(self.icons.len(), self.apps.len()),
            apps_layout,
            list_rows,
            self.list_overflow,
            self.auto_rows,
        );
        self.scroll_row = clamp_scroll(
            self.scroll_row,
            item_count(self.icons.len(), self.apps.len()),
            plan,
        );
        let scroll_row = self.scroll_row;
        let mut textures = self.textures.clone();
        let hover = self.hover;
        let mut hits = Hits::default();
        let raw = self.input.take(self.renderer.size(), self.ppp);
        self.renderer.render(gpu, raw, hwnd, pos, |ui| {
            // Texture deltas are only consumed by `Context::run`, so the
            // upload has to happen inside this paint closure.
            for (i, icon) in icons.iter().enumerate() {
                if textures.contains_key(&i) {
                    continue;
                }
                let Some(bitmap) = icon.bitmap.as_ref() else {
                    continue;
                };
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [bitmap.width as usize, bitmap.height as usize],
                    &bitmap.rgba,
                );
                let tex = ui.ctx().load_texture(
                    format!("tray:{i}:{}", icon.label),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                textures.insert(i, tex);
            }
            for (i, app) in apps.iter().enumerate() {
                let key = icons.len() + i;
                if textures.contains_key(&key) {
                    continue;
                }
                let Some(bitmap) = app.bitmap.as_ref() else {
                    continue;
                };
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [bitmap.width as usize, bitmap.height as usize],
                    &bitmap.rgba,
                );
                let tex = ui.ctx().load_texture(
                    format!("app:{key}:{}", app.aid),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                textures.insert(key, tex);
            }
            hits = paint::draw_panel(
                ui,
                dark,
                backdrop,
                &icons,
                &apps,
                apps_layout,
                plan,
                scroll_row,
                &textures,
                hover,
                loading,
                error.as_deref(),
            );
        })?;
        self.textures = textures;
        self.hits = hits;
        self.next_repaint = Instant::now() + Duration::from_secs(3600);
        Ok(())
    }

    pub(super) fn on_message(
        &mut self,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match msg {
            WM_MOUSEMOVE => {
                let (x, y) = client_pos(lparam, self.ppp);
                if self.scroll_drag {
                    if let Some(bar) = self.hits.scrollbar {
                        self.scroll_from_bar(bar, y);
                    }
                    return None;
                }
                let p = egui::pos2(x, y);
                let hit = self.hits.at(p);
                let over_bar = self.hits.scrollbar_at(p).is_some();
                if self.hover != hit {
                    self.hover = hit;
                    self.next_repaint = Instant::now();
                }
                crate::cursor::set_hand_if(hit.is_some() || over_bar);
                None
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xffff) as u16 as i16;
                if delta != 0 {
                    let count = item_count(self.icons.len(), self.apps.len());
                    let plan = panel_plan(
                        count,
                        self.apps_layout,
                        self.list_rows,
                        self.list_overflow,
                        self.auto_rows,
                    );
                    let step = if delta > 0 { -3 } else { 3 };
                    let first = self.scroll_row as isize + step;
                    self.scroll_row = clamp_scroll(first.max(0) as usize, count, plan);
                    self.next_repaint = Instant::now();
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let (x, y) = client_pos(lparam, self.ppp);
                if let Some(bar) = self.hits.scrollbar_at(egui::pos2(x, y)) {
                    self.scroll_drag = true;
                    self.scroll_from_bar(bar, y);
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                if self.scroll_drag {
                    self.scroll_drag = false;
                    return Some(LRESULT(0));
                }
                let (x, y) = client_pos(lparam, self.ppp);
                if let Some(hit) = self.hits.at(egui::pos2(x, y)) {
                    self.pending = Some(hit);
                }
                Some(LRESULT(0))
            }
            WM_RBUTTONDOWN | WM_RBUTTONUP => {
                let (x, y) = client_pos(lparam, self.ppp);
                if let Some(TrayCmd::Activate(i)) = self.hits.at(egui::pos2(x, y)) {
                    self.pending = Some(TrayCmd::Menu(i));
                }
                Some(LRESULT(0))
            }
            WM_SETCURSOR => {
                crate::cursor::set_hand_if(self.hover.is_some() || self.scroll_drag);
                Some(LRESULT(1))
            }
            WM_KEYDOWN => {
                if wparam.0 == VK_ESCAPE {
                    self.hide();
                }
                Some(LRESULT(0))
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                unsafe {
                    let _ = BeginPaint(self.hwnd, &mut ps);
                    let _ = EndPaint(self.hwnd, &ps);
                }
                Some(LRESULT(0))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            _ => None,
        }
    }

    fn scroll_from_bar(&mut self, bar: ScrollBar, y: f32) {
        let travel = (bar.track.height() - bar.thumb.height()).max(1.0);
        let t = ((y - bar.track.top()) / travel).clamp(0.0, 1.0);
        self.scroll_row = (t * bar.max_first as f32).round() as usize;
        self.next_repaint = Instant::now();
    }
}
