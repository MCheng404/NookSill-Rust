//! Submission path for one frame: egui -> offscreen texture -> readback ->
//! layered window.
//!
//! The order matters and is the reason this lives in one place:
//!
//! 1. `run_ui` produces a `FullOutput`;
//! 2. upload each `textures_delta.set` entry (glyph atlas, icon textures);
//! 3. `tessellate` -> `update_buffers` writes vertices and indices;
//! 4. `begin_render_pass` with `LoadOp::Clear(TRANSPARENT)`: the transparent
//!    clear is what lets the desktop show through, while `Load` or any opaque
//!    colour turns the window into a solid block;
//! 5. `copy_texture_to_buffer` -> synchronous readback -> premultiplied BGRA
//!    into the DIB;
//! 6. `UpdateLayeredWindow` hands the result to DWM;
//! 7. free `textures_delta.free`, then call `clear()` - skipping it trips an
//!    assertion in `Drop`.
//!
//! The offscreen target must be sRGB ([`Gpu::COLOR_FORMAT`]). With
//! `Rgba8Unorm` egui applies its own gamma encoding and the readback turns
//! panel grey 24 into grey 81.

use std::time::{Duration, Instant};

use egui_wgpu::wgpu::TextureView;
use egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor};
use windows::Win32::Foundation::HWND;

use crate::gpu::{Gpu, GpuError};
use crate::offscreen::Offscreen;
use crate::present::LayeredPresenter;
pub use crate::present::Reflection;

/// The two things the caller needs after a frame is rendered.
///
/// `egui::FullOutput` is not returned: shapes and texture deltas are already
/// consumed inside `render`, and handing them out would invite double
/// processing.
#[derive(Clone, Copy, Debug)]
pub struct FrameOutcome {
    /// Cursor shape egui wants (used by `WM_SETCURSOR`).
    pub cursor: egui::CursorIcon,
    /// When to repaint next; `Duration::MAX` = nothing pending, block on messages.
    pub repaint_delay: Duration,
}

/// Frost may come from the GPU compute target or the CPU fallback image.
enum FrostLayer {
    Gpu { id: egui::TextureId },
    Cpu(egui::TextureHandle),
}

impl FrostLayer {
    fn id(&self) -> egui::TextureId {
        match self {
            Self::Gpu { id } => *id,
            Self::Cpu(handle) => handle.id(),
        }
    }
}

/// Render target plus presenter; one per window.
pub struct FrameRenderer {
    ctx: egui::Context,
    renderer: Renderer,
    /// GPU target and readback buffer; allocated on the first frame so a
    /// preloaded panel that is never opened costs nothing.
    offscreen: Option<Offscreen>,
    /// Layered-window DIB. Plain system memory on every adapter, so it is the
    /// whole working-set cost of an idle window and is released while hidden.
    presenter: Option<LayeredPresenter>,
    /// Recorded even with nothing allocated, so `resize` and frost UVs stay right.
    size: (u32, u32),
    samples: u32,
    pixels_per_point: f32,
    device: egui_wgpu::wgpu::Device,
    queue: egui_wgpu::wgpu::Queue,
    /// Shared compute runtime; also registers native textures with egui.
    shaders: crate::shaders::ShaderRuntime,
    /// Lazily created: only windows that enable frost pay for the pipeline.
    blur: Option<crate::shaders::frost::GpuBlur>,
    /// Size of the current base texture; a size change requires a rebuild.
    frost_size: Option<(u32, u32)>,
    /// Smoke compute output, registered after `run_ui` produces it.
    smoke: Option<crate::shaders::smoke::SharedLayer>,
    /// Reflection parameters; `None` = draw none (settings window and menus).
    reflection: Option<Reflection>,
    /// Frost background layer, drawn below the UI (see `crate::frost`).
    frost: Option<FrostLayer>,
    /// Sheet corner radius in logical points; 0 draws a square rect.
    frost_corner: f32,
    /// Low-frequency luminance field of the last capture, for the glow mesh.
    glow: Option<crate::frost::glow::Field>,
    /// When the field last moved, so easing is cadence-independent.
    glow_at: Option<std::time::Instant>,
    /// Whether the background layer covers the whole window on every frame.
    ///
    /// True for the popups, whose window *is* the blurred panel. False for the
    /// dock: its window also holds the hover area above the bar and the
    /// reflection margin, so the bar and each widget card sample the backdrop
    /// themselves (`frost::Backdrop` + `dock::chrome::rounded_frost`).
    frost_whole: bool,
    /// Live capture thread while the panel is visible; `None` = one capture at open.
    live: Option<crate::frost::Live>,
    /// Last [`crate::frost::Spec`]; live frames need it for radius and corners.
    frost_spec: Option<crate::frost::Spec>,
    /// Window behind the one-shot CPU frost, so a radius change can re-capture
    /// without a polling thread (ADR-119).
    frost_hwnd: Option<HWND>,
    /// DWM supplies the blur, so there is no texture of ours but a blurred
    /// backdrop still exists behind the window.
    system_backdrop: bool,
    /// Deadline egui asked for on the last frame; `None` means no repaint.
    next_repaint: Option<Instant>,
}

impl std::fmt::Debug for FrameRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrameRenderer")
            .field("size", &self.size)
            .field("pixels_per_point", &self.pixels_per_point)
            .finish_non_exhaustive()
    }
}

/// Convert egui's `repaint_delay` into a deadline. `Duration::MAX` means idle.
fn repaint_deadline(delay: Duration, now: Instant) -> Option<Instant> {
    if delay == Duration::MAX {
        None
    } else if delay.is_zero() {
        Some(now)
    } else {
        // Cap the add so a pathological delay cannot overflow `Instant`.
        Some(now + delay.min(Duration::from_secs(3600)))
    }
}

mod frost_state;
mod render;
mod setup;

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(w: u32, h: u32) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w as f32, h as f32),
            )),
            ..Default::default()
        }
    }

    fn solid(ui: &mut egui::Ui) {
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, egui::Color32::from_rgb(200, 40, 40));
    }

    /// A real layered window, so the present path (and its DIB) is exercised.
    fn layered_window(w: i32, h: i32) -> windows::Win32::Foundation::HWND {
        use windows::core::w;
        use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, RegisterClassW, WNDCLASSW, WS_EX_LAYERED,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
        };
        unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        unsafe {
            let instance = GetModuleHandleW(None).expect("instance");
            let class = WNDCLASSW {
                hInstance: instance.into(),
                lpfnWndProc: Some(proc),
                lpszClassName: w!("NookSillFrameTest"),
                ..Default::default()
            };
            RegisterClassW(&class);
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("NookSillFrameTest"),
                w!("frame-test"),
                WS_POPUP,
                0,
                0,
                w,
                h,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .expect("layered window")
        }
    }

    #[test]
    fn repaint_deadline_maps_egui_states() {
        let now = Instant::now();
        assert_eq!(repaint_deadline(Duration::MAX, now), None);
        assert_eq!(repaint_deadline(Duration::ZERO, now), Some(now));
        assert_eq!(
            repaint_deadline(Duration::from_millis(16), now),
            Some(now + Duration::from_millis(16))
        );
        assert_eq!(
            repaint_deadline(Duration::from_secs(100_000), now),
            Some(now + Duration::from_secs(3600))
        );
    }

    /// The bar frosts its pieces, not its window: its window rect also holds
    /// the hover area above the bar and the reflection strip, and a sheet there
    /// read as a blurred rectangle around the bar.
    ///
    /// The popups keep the sheet, so the switch has to be opt-out, not removed.
    #[test]
    fn backdrop_sheet_is_opt_out() {
        if !crate::test_env::gpu() {
            return;
        }
        let gpu = crate::gpu::Gpu::new("").expect("D3D12 adapter");
        let (w, h) = (64u32, 48u32);
        let image = egui::ColorImage::filled(
            [w as usize, h as usize],
            egui::Color32::from_rgb(200, 40, 40),
        );

        let max_alpha = |sheet: bool| {
            let mut f = FrameRenderer::new(&gpu, w, h, 1.0).expect("renderer");
            f.set_frost(image.clone());
            f.set_frost_whole_window(sheet);
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(w as f32, h as f32),
                )),
                ..Default::default()
            };
            let (pixels, _) = f.render_rgba(&gpu, raw, |_| {}).expect("frame");
            let (px, _) = pixels.as_chunks::<4>();
            px.iter().map(|p| p[3]).max().unwrap_or(0)
        };

        assert_eq!(max_alpha(true), 255, "弹窗要整窗铺底");
        assert_eq!(max_alpha(false), 0, "栏体不该整窗铺底");
    }

    /// A preloaded panel is never drawn, so it must not hold a GPU target or a
    /// DIB for its whole lifetime.
    #[test]
    fn hidden_renderer_holds_no_pixel_buffers() {
        if !crate::test_env::gpu() {
            return;
        }
        let gpu = Gpu::new("").expect("D3D12 adapter");
        let mut f = FrameRenderer::new(&gpu, 64, 48, 1.0).expect("renderer");
        assert!(f.dib_released(), "新建的隐藏窗口不该先占 DIB");
        assert!(f.offscreen.is_none(), "没出过帧就不该建 GPU 目标");
        assert_eq!(f.size(), (64, 48));
        let samples = f.samples();

        // Offscreen screenshots must not drag a DIB in: they have no window.
        f.render_rgba(&gpu, raw(64, 48), solid).expect("frame");
        assert!(f.offscreen.is_some());
        assert!(f.dib_released(), "离屏出帧不需要 DIB");

        let hwnd = layered_window(64, 48);
        f.render(&gpu, raw(64, 48), hwnd, (0, 0), solid)
            .expect("present");
        assert!(!f.dib_released(), "上屏必须先重建 DIB");

        f.release_dib();
        assert!(f.dib_released());
        assert!(f.offscreen.is_some(), "释放 DIB 不该动 GPU 目标");
        assert_eq!(f.size(), (64, 48), "释放不丢尺寸");
        assert_eq!(f.samples(), samples, "释放不改变 MSAA 档位");
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
        }
    }

    /// Releasing is only safe if the rebuilt DIB draws the same image.
    #[test]
    fn release_and_restore_reproduces_the_same_pixels() {
        if !crate::test_env::gpu() {
            return;
        }
        let gpu = Gpu::new("").expect("D3D12 adapter");
        let mut f = FrameRenderer::new(&gpu, 64, 48, 1.0).expect("renderer");
        let hwnd = layered_window(64, 48);
        f.render(&gpu, raw(64, 48), hwnd, (0, 0), solid)
            .expect("present");
        let (before, _) = f.render_rgba(&gpu, raw(64, 48), solid).expect("frame");
        f.release_dib();
        f.render(&gpu, raw(64, 48), hwnd, (0, 0), solid)
            .expect("present after release");
        let (after, _) = f.render_rgba(&gpu, raw(64, 48), solid).expect("frame");
        assert_eq!(before, after, "释放重建后画面必须逐像素一致");
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
        }
    }

    /// Menus resize on every open; a released DIB must not be rebuilt by resize.
    #[test]
    fn resize_with_released_dib_defers_allocation() {
        if !crate::test_env::gpu() {
            return;
        }
        let gpu = Gpu::new("").expect("D3D12 adapter");
        let mut f = FrameRenderer::new(&gpu, 64, 48, 1.0).expect("renderer");
        let hwnd = layered_window(64, 48);
        f.render(&gpu, raw(64, 48), hwnd, (0, 0), solid)
            .expect("present");
        f.release_dib();
        f.resize(&gpu, 96, 64).expect("resize");
        assert!(f.dib_released(), "已释放的 DIB 不该被 resize 重建");
        assert_eq!(f.size(), (96, 64));
        assert_eq!(
            f.offscreen.as_ref().expect("GPU target kept").width(),
            96,
            "留存的 GPU 目标要跟着改尺寸"
        );
        let (pixels, _) = f.render_rgba(&gpu, raw(96, 64), solid).expect("frame");
        assert_eq!(pixels.len(), 96 * 64 * 4, "重建用的是新尺寸");
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
        }
    }
}
