//! Group panel lifecycle: creation, opening and hide timing.

use super::win::{class_pcwstr, wndproc};
use super::*;
use crate::widgets::framework::{self, PanelKind};

impl GroupWindow {
    /// Creates the window (hidden).
    pub fn new(gpu: &Gpu, ppp: f32, dark: bool) -> Result<Pin<Box<Self>>, GpuError> {
        let hinst =
            unsafe { GetModuleHandleW(None) }.map_err(|_| GpuError::Win32("GetModuleHandleW"))?;
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: windows::Win32::Foundation::HINSTANCE(hinst.0),
            lpszClassName: class_pcwstr(),
            hCursor: crate::cursor::class_cursor(),
            hIcon: crate::app_icon().unwrap_or_default(),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&raw const wc);
        }

        let pw = (400.0 * ppp).round() as i32;
        let ph = (300.0 * ppp).round() as i32;
        let (x, y) = nooksill_platform::display::centered_on_target(pw, ph);
        let title = windows::core::HSTRING::from(nooksill_core::i18n::t("NookSill Group"));
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_APPWINDOW | WS_EX_TOPMOST,
                class_pcwstr(),
                windows::core::PCWSTR(title.as_ptr()),
                WS_POPUP,
                x,
                y,
                pw,
                ph,
                None,
                None,
                Some(windows::Win32::Foundation::HINSTANCE(hinst.0)),
                None,
            )
        }
        .map_err(|_| GpuError::Win32("CreateWindowExW (group panel)"))?;

        let lease = crate::widgets::framework::WindowLease::new(hwnd);
        let renderer = FrameRenderer::new(gpu, pw as u32, ph as u32, ppp)?;
        let hwnd = lease.defuse();
        let mut win = Box::pin(Self {
            hwnd,
            renderer,
            input: crate::input::Input::default(),
            pos: (x, y),
            ppp,
            dark,
            visible: false,
            title: String::new(),
            kids: Vec::new(),
            fan: FanSpec::default(),
            icons: HashMap::new(),
            asked: HashSet::new(),
            loader: None,
            hover: None,
            press: None,
            released: None,
            action: GroupAction::None,
            scroll: 0.0,
            open_folder: None,
            next_repaint: None,
        });
        win.attach();
        // Own icon thread: textures cannot be reused across egui contexts.
        win.loader = IconLoader::spawn(Waker::new(hwnd), Some(gpu)).ok();
        Ok(win)
    }

    pub(super) fn attach(&mut self) {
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

    /// Opens the panel. `anchor` is the screen rect (physical px) of the
    /// group on the Dock; the panel pops out above it.
    #[expect(
        clippy::too_many_arguments,
        reason = "面板打开参数较多，拆结构体反而增加调用方样板"
    )]
    pub fn open(
        &mut self,
        gpu: &Gpu,
        title: &str,
        kids: Vec<GroupKid>,
        anchor: (i32, i32, i32, i32),
        fan: FanSpec,
        edge: nooksill_core::config::Edge,
        open_folder: Option<String>,
    ) -> Result<(), GpuError> {
        self.title = title.to_owned();
        self.kids = kids;
        self.open_folder = open_folder;
        self.scroll = 0.0;
        // A tall column may not fit the screen; the fitting step may fall back
        // to the grid, so the stored spec is what paint and hit tests use.
        let (al, at, ar, ab) = anchor;
        let cx = (al + ar) / 2;
        let work = nooksill_platform::display::work_area_at(cx, at);
        let avail = (
            work.width() as f32 / self.ppp - 16.0,
            work.height() as f32 / self.ppp - 16.0,
        );
        self.fan = fitting_spec(self.kids.len(), fan, avail);
        // A different group invalidates the icon cache: the indices no
        // longer point at the same things.
        self.icons.clear();
        self.asked.clear();
        self.hover = None;
        self.press = None;
        self.released = None;
        self.action = GroupAction::None;

        let (lw, lh) = logical_size(self.kids.len(), &self.fan);
        let pw = (lw * self.ppp).round() as i32;
        let ph = (lh * self.ppp).round() as i32;
        self.renderer.resize(gpu, pw as u32, ph as u32)?;

        let card = (al as f32, at as f32, ar as f32, ab as f32);
        let (x, y) = framework::show_panel_active(
            &mut self.renderer,
            self.hwnd,
            PanelKind::Group,
            (pw, ph),
            Some(card),
            edge,
            self.ppp,
        );
        self.pos = (x, y);
        self.visible = true;
        // `GridBlur` is a percentage of the global radius. The backdrop was
        // just started with the default spec, so scale it in place instead of
        // restarting the capture thread.
        if !self.fan.fan && self.fan.grid_blur != 100 {
            if let Some(mut spec) = self.renderer.frost_spec() {
                let scaled = (spec.radius as f32 * self.fan.grid_blur as f32 / 100.0)
                    .round()
                    .max(1.0) as u32;
                spec.radius = scaled;
                self.renderer.set_frost_spec(spec);
            }
        }
        self.next_repaint = Some(Instant::now());
        Ok(())
    }

    /// Path of child `k`; folder rows use this instead of the item list.
    #[must_use]
    pub fn kid_path(&self, k: usize) -> Option<String> {
        self.kids.get(k).map(|kid| kid.path.clone())
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        framework::hide_panel(&mut self.renderer, self.hwnd);
        self.hover = None;
        self.press = None;
    }

    /// Takes the pending action.
    pub fn take_action(&mut self) -> GroupAction {
        std::mem::replace(&mut self.action, GroupAction::None)
    }

    /// Whether a repaint is due, including a new backdrop capture.
    #[must_use]
    pub fn due(&mut self) -> bool {
        self.visible
            && (self.next_repaint.is_some_and(|t| t <= Instant::now())
                || self.renderer.frost_pending())
    }

    /// Follows `WidgetTheme`, which can change while the panel is alive.
    /// Returns whether the theme actually flipped.
    pub fn set_dark(&mut self, dark: bool) -> bool {
        if self.dark == dark {
            return false;
        }
        self.dark = dark;
        self.next_repaint = Some(Instant::now());
        true
    }
}
