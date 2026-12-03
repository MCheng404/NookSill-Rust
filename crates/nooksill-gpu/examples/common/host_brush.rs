//! HostBackdropBrush on a plain Win32 window, without Win2D.
//!
//! Pulled in with `#[path = "common/host_brush.rs"] mod host_brush;`.
//!
//! TuckPane's blur is a Win2D `GaussianBlurEffect` handed to
//! `CreateEffectFactory`. Win2D is not a dependency here, and the measurement
//! says it is not needed for a basic frosted look: on this build DWM already
//! hands the brush system-blurred content, so the raw brush softens a 64 px
//! pattern into blobs and erases 3 px stripes on its own.
//!
//! The root is a container rather than the backdrop visual itself, so a caller
//! can stack a content visual above the material.

use windows::core::Interface;
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBackdropBrush, Compositor, ContainerVisual, SpriteVisual, Visual,
};
use windows_numerics::Vector2;

/// Keeps the whole chain alive: dropping any link tears the visual down.
pub struct HostBrush {
    _controller: DispatcherQueueController,
    pub compositor: Compositor,
    _target: DesktopWindowTarget,
    pub root: ContainerVisual,
    backdrop: SpriteVisual,
    _brush: CompositionBackdropBrush,
}

impl HostBrush {
    /// Adds a visual above the backdrop; order of insertion is paint order.
    pub fn push(&self, visual: &Visual) -> Result<(), String> {
        let children = self.root.Children().map_err(|e| format!("children {e}"))?;
        children
            .InsertAtTop(visual)
            .map_err(|e| format!("insert {e}"))
    }

    /// The material does not follow the window on its own: both the container
    /// and the backdrop visual carry an explicit size.
    pub fn resize(&self, w: f32, h: f32) -> Result<(), String> {
        self.root
            .SetSize(Vector2::new(w, h))
            .map_err(|e| format!("root_resize {e}"))?;
        self.backdrop
            .SetSize(Vector2::new(w, h))
            .map_err(|e| format!("backdrop_resize {e}"))
    }
}

/// Each step reports its own HRESULT so a failure names the exact stage.
///
/// `topmost` is `CreateDesktopWindowTarget`'s second argument. Measured: both
/// values produce byte-identical output, so it does not let GDI content show
/// through from the window's redirection bitmap -- once a target is attached
/// the visual tree owns the surface and content has to join the tree.
pub fn attach(hwnd: HWND, w: f32, h: f32, topmost: bool) -> Result<HostBrush, String> {
    let stage = |e: windows::core::Error| format!("{}", e.code().0);
    // The queue must live on THIS thread: `Compositor::new` checks the calling
    // thread for a DispatcherQueue and returns E_ACCESSDENIED without one,
    // which is what `CreateOnDedicatedThread` produces.
    let options = DispatcherQueueOptions {
        dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
        threadType: DQTYPE_THREAD_CURRENT,
        apartmentType: DQTAT_COM_STA,
    };
    let controller = unsafe { CreateDispatcherQueueController(options) }
        .map_err(|e| format!("queue {}", stage(e)))?;
    let compositor = Compositor::new().map_err(|e| format!("compositor {}", stage(e)))?;
    let interop: ICompositorDesktopInterop = compositor
        .cast()
        .map_err(|e| format!("interop {}", stage(e)))?;
    let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, topmost) }
        .map_err(|e| format!("target {}", stage(e)))?;

    let root = compositor
        .CreateContainerVisual()
        .map_err(|e| format!("root {}", stage(e)))?;
    root.SetSize(Vector2::new(w, h))
        .map_err(|e| format!("root_size {}", stage(e)))?;

    let backdrop = compositor
        .CreateSpriteVisual()
        .map_err(|e| format!("visual {}", stage(e)))?;
    backdrop
        .SetSize(Vector2::new(w, h))
        .map_err(|e| format!("size {}", stage(e)))?;
    let brush = compositor
        .CreateHostBackdropBrush()
        .map_err(|e| format!("host_brush {}", stage(e)))?;
    backdrop
        .SetBrush(&brush)
        .map_err(|e| format!("set_brush {}", stage(e)))?;
    root.Children()
        .map_err(|e| format!("children {}", stage(e)))?
        .InsertAtTop(&backdrop)
        .map_err(|e| format!("insert_backdrop {}", stage(e)))?;

    target
        .SetRoot(&root)
        .map_err(|e| format!("set_root {}", stage(e)))?;
    Ok(HostBrush {
        _controller: controller,
        compositor,
        _target: target,
        root,
        backdrop,
        _brush: brush,
    })
}
