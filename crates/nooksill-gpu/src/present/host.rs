//! HostBackdrop presentation: DWM supplies the blur, a visual tree carries us.
//!
//! Two facts from the spike shape this module. First, DWM already hands
//! `CreateHostBackdropBrush` system-blurred content on this build, so no Win2D
//! gaussian is needed for a frosted look -- and no radius is available either.
//! Second, once a `DesktopWindowTarget` is attached the visual tree owns the
//! window surface: `CreateDesktopWindowTarget(hwnd, false)` produced
//! byte-identical output to `true`, so GDI content cannot show through from
//! underneath. Everything visible has to join the tree.
//!
//! The content visual is fed from the same premultiplied buffer the layered path
//! writes into its DIB. `IDXGISurface1::GetDC` plus a GDI blit would be shorter,
//! but GDI cannot lay down a meaningful alpha byte, so every pixel it touched
//! would come out opaque; a texture copy keeps alpha byte for byte.

use std::sync::Mutex;

use windows::core::Interface;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::{HWND, POINT, SIZE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::Win32::System::WinRT::Composition::{
    ICompositionDrawingSurfaceInterop, ICompositorDesktopInterop, ICompositorInterop,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBackdropBrush, CompositionDrawingSurface, CompositionGeometricClip,
    CompositionGraphicsDevice, CompositionRoundedRectangleGeometry, CompositionSurfaceBrush,
    Compositor, ContainerVisual, SpriteVisual,
};
use windows_numerics::Vector2;

use crate::gpu::GpuError;

/// The expensive half, built once per process.
///
/// Measured: creating the queue, the compositor and a D3D11 device costs
/// 135-174 ms. Presenters are dropped when a window hides, so paying that per
/// window would put a visible hitch on every menu open. Only the per-window
/// target, visuals and surface are rebuilt; this part is shared.
///
/// Every caller renders on the UI thread, which is also the thread the
/// dispatcher queue is created on -- `Compositor` requires that.
struct Shared {
    _controller: DispatcherQueueController,
    compositor: Compositor,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    _gfx: CompositionGraphicsDevice,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

fn with_shared<T>(f: impl FnOnce(&Shared) -> Result<T, GpuError>) -> Result<T, GpuError> {
    let mut guard = SHARED
        .lock()
        .map_err(|_| GpuError::Win32("Host backdrop state poisoned"))?;
    if guard.is_none() {
        *guard = Some(init_shared()?);
    }
    f(guard.as_ref().expect("initialised above"))
}

fn init_shared() -> Result<Shared, GpuError> {
    // The queue must live on THIS thread: `Compositor::new` checks the calling
    // thread for a DispatcherQueue and returns E_ACCESSDENIED without one,
    // which is exactly what `CreateOnDedicatedThread` produces.
    let options = DispatcherQueueOptions {
        dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
        threadType: DQTYPE_THREAD_CURRENT,
        apartmentType: DQTAT_COM_STA,
    };
    // SAFETY: `options` is a fully initialised struct of the declared size.
    let controller = unsafe { CreateDispatcherQueueController(options) }
        .map_err(|_| GpuError::Win32("CreateDispatcherQueueController"))?;
    let compositor = Compositor::new().map_err(|_| GpuError::Win32("Compositor::new"))?;

    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    // SAFETY: every out-parameter is a live local; BGRA support is required or
    // the composition device refuses the drawing surface.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    }
    .map_err(|_| GpuError::Win32("D3D11CreateDevice"))?;
    let device = device.ok_or(GpuError::Win32("D3D11 no device"))?;
    let context = context.ok_or(GpuError::Win32("D3D11 no context"))?;
    let interop: ICompositorInterop = compositor
        .cast()
        .map_err(|_| GpuError::Win32("ICompositorInterop"))?;
    // SAFETY: the device is alive and held by this struct.
    let gfx = unsafe { interop.CreateGraphicsDevice(&device) }
        .map_err(|_| GpuError::Win32("CreateGraphicsDevice"))?;
    Ok(Shared {
        _controller: controller,
        compositor,
        device,
        context,
        _gfx: gfx,
    })
}

/// One clipped piece of the material. The dock needs several: the bar capsule,
/// the merged widget capsule and the separate cards are disjoint rounded rects.
struct Layer {
    visual: SpriteVisual,
    geometry: CompositionRoundedRectangleGeometry,
    _clip: CompositionGeometricClip,
    shape: Option<(f32, f32, f32, f32, f32)>,
}

/// The whole chain, held because dropping any link tears the visual down.
pub struct HostTarget {
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    compositor: Compositor,
    layers: Vec<Layer>,
    _backdrop_brush: CompositionBackdropBrush,
    _surface: CompositionDrawingSurface,
    interop: ICompositionDrawingSurfaceInterop,
    content: SpriteVisual,
    _surface_brush: CompositionSurfaceBrush,
    /// Reused staging texture; recreated only when the surface changes size.
    upload_tex: Option<ID3D11Texture2D>,
    width: u32,
    height: u32,
}

impl std::fmt::Debug for HostTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostTarget")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

/// Build the per-window tree and upload surface on the shared compositor.
pub fn attach(hwnd: HWND, width: u32, height: u32) -> Result<HostTarget, GpuError> {
    if width == 0 || height == 0 {
        return Err(GpuError::Win32("Invalid host backdrop size"));
    }
    with_shared(|shared| {
        let compositor = &shared.compositor;
        let desktop: ICompositorDesktopInterop = compositor
            .cast()
            .map_err(|_| GpuError::Win32("ICompositorDesktopInterop"))?;
        // SAFETY: the handle belongs to this process and outlives the target.
        let target = unsafe { desktop.CreateDesktopWindowTarget(hwnd, true) }
            .map_err(|_| GpuError::Win32("CreateDesktopWindowTarget"))?;

        let (w, h) = (width as f32, height as f32);
        let root = compositor
            .CreateContainerVisual()
            .map_err(|_| GpuError::Win32("CreateContainerVisual"))?;
        root.SetSize(Vector2::new(w, h))
            .map_err(|_| GpuError::Win32("root size"))?;
        let backdrop_brush = compositor
            .CreateHostBackdropBrush()
            .map_err(|_| GpuError::Win32("CreateHostBackdropBrush"))?;
        // The backdrop must be cut to the shape the material covers. Unclipped
        // it fills the whole window rect, and the dock window is much larger
        // than the bar: it carries a reflection strip and wide margins, all of
        // which came out as a frosted slab. Measured unclipped: 100% of the
        // clear pixels drifted (104360 px on a dock-shaped frame).
        //
        // Per-pixel masking is not available here. A mask brush rejects a
        // backdrop brush as its source ("Unsupported source brush type",
        // E_INVALIDARG), and routing the backdrop through a visual surface first
        // made the leak worse rather than better (clear drift 74.9 -> 140.8).
        // A geometric clip on the visual is the supported way, so the caller
        // supplies the material's rounded rects.

        let surface = shared
            ._gfx
            .CreateDrawingSurface(
                windows::Foundation::Size {
                    Width: w,
                    Height: h,
                },
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                DirectXAlphaMode::Premultiplied,
            )
            .map_err(|_| GpuError::Win32("CreateDrawingSurface"))?;
        let interop: ICompositionDrawingSurfaceInterop = surface
            .cast()
            .map_err(|_| GpuError::Win32("ICompositionDrawingSurfaceInterop"))?;
        let surface_brush = compositor
            .CreateSurfaceBrush()
            .map_err(|_| GpuError::Win32("CreateSurfaceBrush"))?;
        surface_brush
            .SetSurface(&surface)
            .map_err(|_| GpuError::Win32("SetSurface"))?;
        let content = compositor
            .CreateSpriteVisual()
            .map_err(|_| GpuError::Win32("content visual"))?;
        content
            .SetSize(Vector2::new(w, h))
            .map_err(|_| GpuError::Win32("content size"))?;
        content
            .SetBrush(&surface_brush)
            .map_err(|_| GpuError::Win32("content brush"))?;
        // Insertion order is paint order, so the content lands above the material.
        root.Children()
            .map_err(|_| GpuError::Win32("root children"))?
            .InsertAtTop(&content)
            .map_err(|_| GpuError::Win32("insert content"))?;
        target
            .SetRoot(&root)
            .map_err(|_| GpuError::Win32("SetRoot"))?;

        Ok(HostTarget {
            _target: target,
            root,
            compositor: compositor.clone(),
            layers: Vec::new(),
            _backdrop_brush: backdrop_brush,
            _surface: surface,
            interop,
            content,
            _surface_brush: surface_brush,
            upload_tex: None,
            width,
            height,
        })
    })
}

impl HostTarget {
    /// Confine the material to the shapes the caller draws, in window pixels.
    ///
    /// An empty slice means the whole window, which is right for a panel whose
    /// window is its own silhouette. The dock passes its bar and cards instead:
    /// its window also carries the reflection strip and the margins around them.
    pub fn set_clips(&mut self, clips: &[super::Clip]) -> Result<(), GpuError> {
        let want = clips.len().max(1);
        while self.layers.len() < want {
            self.push_layer()?;
        }
        let full = (0.0, 0.0, self.width as f32, self.height as f32, 0.0);
        for (i, layer) in self.layers.iter_mut().enumerate() {
            // Spare layers stay in the tree but collapse to nothing, so a
            // shrinking shape list does not leave a stale piece of material.
            let shape = clips.get(i).map_or(
                if clips.is_empty() {
                    full
                } else {
                    (0.0, 0.0, 0.0, 0.0, 0.0)
                },
                |c| (c.x, c.y, c.w, c.h, c.radius),
            );
            if layer.shape == Some(shape) {
                continue;
            }
            let (x, y, w, h, r) = shape;
            layer
                .geometry
                .SetOffset(Vector2::new(x, y))
                .map_err(|_| GpuError::Win32("clip offset"))?;
            layer
                .geometry
                .SetSize(Vector2::new(w, h))
                .map_err(|_| GpuError::Win32("clip size"))?;
            layer
                .geometry
                .SetCornerRadius(Vector2::new(r, r))
                .map_err(|_| GpuError::Win32("clip radius"))?;
            layer.shape = Some(shape);
        }
        Ok(())
    }

    /// Add one more clipped backdrop below the content visual.
    fn push_layer(&mut self) -> Result<(), GpuError> {
        let c = &self.compositor;
        let visual = c
            .CreateSpriteVisual()
            .map_err(|_| GpuError::Win32("backdrop visual"))?;
        visual
            .SetSize(Vector2::new(self.width as f32, self.height as f32))
            .map_err(|_| GpuError::Win32("backdrop size"))?;
        visual
            .SetBrush(&self._backdrop_brush)
            .map_err(|_| GpuError::Win32("backdrop brush"))?;
        let geometry = c
            .CreateRoundedRectangleGeometry()
            .map_err(|_| GpuError::Win32("CreateRoundedRectangleGeometry"))?;
        let clip = c
            .CreateGeometricClip()
            .map_err(|_| GpuError::Win32("CreateGeometricClip"))?;
        clip.SetGeometry(&geometry)
            .map_err(|_| GpuError::Win32("clip geometry"))?;
        visual
            .SetClip(&clip)
            .map_err(|_| GpuError::Win32("backdrop clip"))?;
        // Below the content, above any earlier layer; order among the pieces
        // does not matter because they are disjoint.
        self.root
            .Children()
            .map_err(|_| GpuError::Win32("root children"))?
            .InsertAtBottom(&visual)
            .map_err(|_| GpuError::Win32("insert backdrop"))?;
        self.layers.push(Layer {
            visual,
            geometry,
            _clip: clip,
            shape: None,
        });
        Ok(())
    }

    /// Four sizes move together: the material container, the backdrop visual,
    /// the surface's pixel allocation and the content visual's layout size.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), GpuError> {
        if (width, height) == (self.width, self.height) {
            return Ok(());
        }
        if width == 0 || height == 0 {
            return Err(GpuError::Win32("Invalid host backdrop size"));
        }
        let size = Vector2::new(width as f32, height as f32);
        self.root
            .SetSize(size)
            .map_err(|_| GpuError::Win32("root resize"))?;
        self.content
            .SetSize(size)
            .map_err(|_| GpuError::Win32("content resize"))?;
        let pixels = SIZE {
            cx: width as i32,
            cy: height as i32,
        };
        // SAFETY: the interop belongs to the live surface held here.
        unsafe { self.interop.Resize(pixels) }.map_err(|_| GpuError::Win32("surface resize"))?;
        self.width = width;
        self.height = height;
        self.upload_tex = None;
        for layer in &mut self.layers {
            layer
                .visual
                .SetSize(size)
                .map_err(|_| GpuError::Win32("backdrop resize"))?;
            // A full-window clip has to follow the new size, so drop the cache.
            layer.shape = None;
        }
        Ok(())
    }

    /// Copy a premultiplied, top-down, tightly packed BGRA frame into the tree.
    pub fn upload(&mut self, bgra: &[u8]) -> Result<(), GpuError> {
        let want = (self.width * self.height * 4) as usize;
        if bgra.len() != want {
            return Err(GpuError::Win32("Host backdrop buffer size mismatch"));
        }
        // One staging texture for the life of the surface. Creating it per frame
        // made every present pay a GPU allocation and a driver-side destroy for
        // a buffer whose size only changes on resize.
        if self.upload_tex.is_none() {
            self.upload_tex = Some(self.make_upload_tex()?);
        }
        let src = self
            .upload_tex
            .as_ref()
            .expect("upload texture ensured above");
        with_shared(|shared| {
            // SAFETY: the texture belongs to this device and matches the frame
            // size; the pitch matches the validated buffer length.
            unsafe {
                shared.context.UpdateSubresource(
                    src,
                    0,
                    None,
                    bgra.as_ptr().cast(),
                    self.width * 4,
                    0,
                );
            }

            let mut offset = POINT::default();
            // SAFETY: `offset` is a live local; BeginDraw hands back the surface's
            // current backing texture, which is only valid until EndDraw.
            let dst: IDXGISurface = unsafe { self.interop.BeginDraw(None, &mut offset) }
                .map_err(|_| GpuError::Win32("BeginDraw"))?;
            let dst: ID3D11Texture2D = dst
                .cast()
                .map_err(|_| GpuError::Win32("Surface as texture"))?;
            // SAFETY: both textures belong to this device, and the destination
            // offset is the one BeginDraw reported.
            unsafe {
                shared.context.CopySubresourceRegion(
                    &dst,
                    0,
                    offset.x.max(0) as u32,
                    offset.y.max(0) as u32,
                    0,
                    src,
                    0,
                    None,
                );
                // The copy is only queued on the immediate context; submitting
                // it before EndDraw keeps the surface's contents ordered with
                // the draw that publishes them.
                shared.context.Flush();
                self.interop.EndDraw()
            }
            .map_err(|_| GpuError::Win32("EndDraw"))
        })
    }

    /// The staging texture the frame is copied through, sized to the surface.
    fn make_upload_tex(&self) -> Result<ID3D11Texture2D, GpuError> {
        with_shared(|shared| {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: self.width,
                Height: self.height,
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
            let mut tex: Option<ID3D11Texture2D> = None;
            // SAFETY: no initial data; the first upload fills it before any read.
            unsafe { shared.device.CreateTexture2D(&desc, None, Some(&mut tex)) }
                .map_err(|_| GpuError::Win32("CreateTexture2D"))?;
            tex.ok_or(GpuError::Win32("No upload texture"))
        })
    }
}
