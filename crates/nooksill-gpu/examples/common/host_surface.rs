//! Content above a HostBackdropBrush, fed from a plain RGBA byte buffer.
//!
//! Pulled in with `#[path = "common/host_surface.rs"] mod host_surface;`.
//!
//! The obvious shortcut is `IDXGISurface1::GetDC` plus a GDI blit, which would
//! let the existing DIB path paint straight into the surface. It is a trap: GDI
//! cannot write a meaningful alpha channel, so every pixel it touches comes out
//! opaque and the panel loses its transparency.
//!
//! So this uploads the buffer as a D3D11 texture and copies it into the surface
//! instead. Premultiplied alpha survives byte for byte, there is no readback,
//! and the buffer the dock already produces is the input.

use windows::core::Interface;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
    D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::Win32::System::WinRT::Composition::{
    ICompositionDrawingSurfaceInterop, ICompositorInterop,
};
use windows::UI::Composition::{
    CompositionDrawingSurface, CompositionGraphicsDevice, CompositionSurfaceBrush, Compositor,
    SpriteVisual,
};
use windows_numerics::Vector2;

use super::host_brush::HostBrush;

/// Dropping any link tears the content visual down, so all of them are held.
pub struct HostSurface {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    _gfx: CompositionGraphicsDevice,
    _surface: CompositionDrawingSurface,
    interop: ICompositionDrawingSurfaceInterop,
    _visual: SpriteVisual,
    _brush: CompositionSurfaceBrush,
    w: u32,
    h: u32,
}

pub fn attach(host: &HostBrush, w: u32, h: u32) -> Result<HostSurface, String> {
    let stage = |e: windows::core::Error| format!("{}", e.code().0);
    let compositor: &Compositor = &host.compositor;

    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            // Without BGRA support the composition device refuses the surface.
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    }
    .map_err(|e| format!("d3d11 {}", stage(e)))?;
    let device = device.ok_or("d3d11 no device")?;
    let context = context.ok_or("d3d11 no context")?;

    let interop: ICompositorInterop = compositor
        .cast()
        .map_err(|e| format!("compositor_interop {}", stage(e)))?;
    let gfx = unsafe { interop.CreateGraphicsDevice(&device) }
        .map_err(|e| format!("gfx_device {}", stage(e)))?;

    let surface = gfx
        .CreateDrawingSurface(
            windows::Foundation::Size {
                Width: w as f32,
                Height: h as f32,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )
        .map_err(|e| format!("drawing_surface {}", stage(e)))?;
    let draw: ICompositionDrawingSurfaceInterop = surface
        .cast()
        .map_err(|e| format!("surface_interop {}", stage(e)))?;

    let brush = compositor
        .CreateSurfaceBrush()
        .map_err(|e| format!("surface_brush {}", stage(e)))?;
    brush
        .SetSurface(&surface)
        .map_err(|e| format!("set_surface {}", stage(e)))?;
    let visual = compositor
        .CreateSpriteVisual()
        .map_err(|e| format!("content_visual {}", stage(e)))?;
    visual
        .SetSize(Vector2::new(w as f32, h as f32))
        .map_err(|e| format!("content_size {}", stage(e)))?;
    visual
        .SetBrush(&brush)
        .map_err(|e| format!("content_brush {}", stage(e)))?;
    host.push(
        &visual
            .cast()
            .map_err(|e| format!("as_visual {}", stage(e)))?,
    )?;

    Ok(HostSurface {
        device,
        context,
        _gfx: gfx,
        _surface: surface,
        interop: draw,
        _visual: visual,
        _brush: brush,
        w,
        h,
    })
}

impl HostSurface {
    /// Three sizes have to move together: the surface's pixel allocation, the
    /// visual's layout size, and the buffer size `upload` validates against.
    pub fn resize(&mut self, w: u32, h: u32) -> Result<(), String> {
        let size = windows::Win32::Foundation::SIZE {
            cx: w as i32,
            cy: h as i32,
        };
        unsafe { self.interop.Resize(size) }.map_err(|e| format!("surface_resize {e}"))?;
        self._visual
            .SetSize(Vector2::new(w as f32, h as f32))
            .map_err(|e| format!("visual_resize {e}"))?;
        self.w = w;
        self.h = h;
        Ok(())
    }

    /// `bgra` is premultiplied, top-down, tightly packed at `w * h * 4`.
    pub fn upload(&self, bgra: &[u8]) -> Result<(), String> {
        let stage = |e: windows::core::Error| format!("{}", e.code().0);
        if bgra.len() != (self.w * self.h * 4) as usize {
            return Err(format!("buffer {} for {}x{}", bgra.len(), self.w, self.h));
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: self.w,
            Height: self.h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: bgra.as_ptr().cast(),
            SysMemPitch: self.w * 4,
            ..Default::default()
        };
        let mut src: Option<ID3D11Texture2D> = None;
        unsafe {
            self.device
                .CreateTexture2D(&desc, Some(&init), Some(&mut src))
        }
        .map_err(|e| format!("upload_texture {}", stage(e)))?;
        let src = src.ok_or("upload no texture")?;

        let mut offset = POINT::default();
        let dst: IDXGISurface = unsafe { self.interop.BeginDraw(None, &mut offset) }
            .map_err(|e| format!("begin_draw {}", stage(e)))?;
        let dst: ID3D11Texture2D = dst.cast().map_err(|e| format!("as_texture {}", stage(e)))?;
        unsafe {
            self.context.CopySubresourceRegion(
                &dst,
                0,
                offset.x.max(0) as u32,
                offset.y.max(0) as u32,
                0,
                &src,
                0,
                None,
            );
        }
        unsafe { self.interop.EndDraw() }.map_err(|e| format!("end_draw {}", stage(e)))
    }
}
