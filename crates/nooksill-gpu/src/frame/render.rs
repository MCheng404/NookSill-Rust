//! Frame submission: egui render, readback and layered presentation.

use super::*;

impl FrameRenderer {
    /// Remaining time until egui's next requested repaint; `None` means idle.
    #[must_use]
    pub fn repaint_in(&self) -> Option<Duration> {
        self.next_repaint
            .map(|at| at.saturating_duration_since(Instant::now()))
    }

    /// Whether egui's repaint deadline has arrived.
    #[must_use]
    pub fn repaint_due(&self) -> bool {
        self.next_repaint.is_some_and(|at| at <= Instant::now())
    }

    /// Whether a blurred backdrop is behind the window, whether we captured it
    /// or DWM supplies it. The panel uses this to pick an opaque or a
    /// translucent tint; holding a texture of our own is a separate question,
    /// answered by [`Self::has_frost`].
    #[must_use]
    pub const fn frost_on(&self) -> bool {
        self.frost.is_some() || self.system_backdrop
    }

    /// Stop (or resume) painting the background layer across the whole window.
    ///
    /// On by default, which is what a popup wants: its window is the panel.
    /// The dock turns it off and draws the backdrop per piece, because its
    /// window also contains the hover area above the bar and the reflection
    /// margin - both transparent, so a full-window sheet would read as a
    /// blurred rectangle around the bar.
    pub const fn set_frost_whole_window(&mut self, on: bool) {
        self.frost_whole = on;
    }

    /// Publish the captured desktop field behind the soft-light overlay.
    ///
    /// Eased rather than snapped: the field is a whole-image average, so a
    /// window opening behind the panel would otherwise lift the entire surface
    /// in one frame (measured +11 bytes at 15% backdrop coverage, +56 at 60%,
    /// dark surface, 80% strength). The first sample is taken whole so opening
    /// a panel is not delayed.
    pub fn set_frost_glow(&mut self, field: crate::frost::glow::Field) {
        /// Seconds to cover about two thirds of a step. Long enough that a
        /// single capture cannot read as a flash, short enough that the
        /// material still tracks the desktop.
        const TAU: f32 = 0.18;
        let now = std::time::Instant::now();
        let eased = match (self.glow, self.glow_at) {
            (Some(prev), Some(at)) => {
                let dt = now.duration_since(at).as_secs_f32();
                prev.ease(field, crate::frost::glow::Field::ease_step(dt, TAU))
            }
            _ => field,
        };
        self.glow = Some(eased);
        self.glow_at = Some(now);
    }

    /// Latest field, so UI panels can repeat the soft-light operator on top
    /// of their own translucent wash.
    #[must_use]
    pub const fn glow_field(&self) -> Option<crate::frost::glow::Field> {
        self.glow
    }

    /// Corner radius of the whole-window sheet, in logical points.
    ///
    /// The texture stays square: the corner is geometry, so it does not inherit
    /// the 25% capture resolution.
    pub fn set_frost_corner(&mut self, corner_pt: f32) {
        self.frost_corner = corner_pt.max(0.0);
    }

    /// The background layer as a [`crate::frost::Backdrop`].
    ///
    /// Windows that paint their background in pieces (the dock bar and its
    /// widget cards) sample this instead of blitting the whole window.
    #[must_use]
    pub fn frost_backdrop(&self) -> Option<crate::frost::Backdrop> {
        let tex = self.frost.as_ref()?.id();
        let (w, h) = self.size();
        // A degenerate scale would make every UV infinite; egui's own minimum
        // is far below any real DPI, so clamping costs nothing.
        let k = self.pixels_per_point.max(0.1);
        Some(crate::frost::Backdrop {
            tex,
            win: [w as f32 / k, h as f32 / k],
        })
    }

    /// The egui `Context`, for `request_repaint` and similar calls.
    #[must_use]
    pub const fn ctx(&self) -> &egui::Context {
        &self.ctx
    }

    #[must_use]
    pub const fn pixels_per_point(&self) -> f32 {
        self.pixels_per_point
    }

    /// Change the scale without rebuilding the target.
    ///
    /// Used when the dock moves to a monitor with a different DPI: egui reads
    /// the value from the next `RawInput`, and the frost radius scales with it.
    pub fn set_pixels_per_point(&mut self, ppp: f32) {
        self.pixels_per_point = ppp;
    }

    #[must_use]
    pub const fn size(&self) -> (u32, u32) {
        self.size
    }

    /// MSAA sample count. The screenshot tool prints it so the
    /// anti-aliasing level can be verified.
    #[must_use]
    pub const fn samples(&self) -> u32 {
        self.samples
    }

    /// Sets the reflection parameters, effective on the next frame.
    /// `None` disables it.
    ///
    /// Reflection lives in the present path rather than in egui: it mirrors
    /// the pixels of the very same frame, which only the readback buffer can
    /// reproduce. Drawing the icons again through egui would be a second
    /// implementation and would drift.
    /// Forward the material silhouette to the presenter (system-backdrop mode).
    pub fn set_material_clip(&mut self, clips: &[crate::present::Clip]) {
        if let Some(p) = self.presenter.as_mut() {
            p.set_material_clip(clips);
        }
    }

    pub const fn set_reflection(&mut self, spec: Option<Reflection>) {
        self.reflection = spec;
    }

    /// Draw a frame and present it. `pos` is the window's screen origin.
    ///
    /// Submission path: draw into the offscreen target, read the pixels back
    /// and write them straight into the layered-window DIB, then hand the DIB
    /// to `UpdateLayeredWindow`.
    pub fn render(
        &mut self,
        gpu: &Gpu,
        raw: egui::RawInput,
        hwnd: HWND,
        pos: (i32, i32),
        build: impl FnMut(&mut egui::Ui),
    ) -> Result<FrameOutcome, GpuError> {
        self.ensure_targets()?;
        let outcome = self.draw_frame(gpu, raw, build);
        {
            let offscreen = self.offscreen.as_ref().expect("targets ensured above");
            let presenter = self.presenter.as_mut().expect("targets ensured above");
            // Write the mapped pixels straight into the DIB: no full-frame
            // Vec allocation and no extra copy. The readback rows are padded
            // to the 256 byte alignment while the DIB rows are tightly
            // packed, so the stride has to be passed along; the DIB holds
            // premultiplied BGRA, which is what the swap produces.
            offscreen
                .with_mapped_pixels(&gpu.device, |data, stride| {
                    presenter.upload_rgba_strided(data, stride as usize);
                    Ok(())
                })
                .map_err(GpuError::Wgpu)?;
            if let Some(spec) = self.reflection {
                presenter.mirror_below(spec);
            }
            presenter.present(hwnd, pos.0, pos.1)?;
        }
        Ok(outcome)
    }

    /// Draw a frame and return premultiplied RGBA pixels without presenting.
    /// Used by offscreen screenshots and pixel regression.
    pub fn render_rgba(
        &mut self,
        gpu: &Gpu,
        raw: egui::RawInput,
        build: impl FnMut(&mut egui::Ui),
    ) -> Result<(Vec<u8>, FrameOutcome), GpuError> {
        // Offscreen only: no window is involved, so no DIB is needed.
        self.ensure_offscreen();
        let outcome = self.draw_frame(gpu, raw, build);
        let pixels = self
            .offscreen
            .as_ref()
            .expect("offscreen ensured above")
            .read_pixels(&gpu.device)
            .map_err(GpuError::Wgpu)?;
        Ok((pixels, outcome))
    }

    /// Submit one frame. Both output paths share this draw code.
    pub(super) fn draw_frame(
        &mut self,
        gpu: &Gpu,
        raw: egui::RawInput,
        mut build: impl FnMut(&mut egui::Ui),
    ) -> FrameOutcome {
        // A live frost frame must land before `run_ui` claims texture deltas.
        self.poll_frost();
        let frost = self.frost.as_ref().map(FrostLayer::id);
        // The dock switches this off: its window rect is not the bar. A
        // full-window sheet there would blur the hover area above the bar and
        // the reflection margin, both of which must stay transparent.
        let frost_whole = self.frost_whole;
        // The dock keeps the sheet off; a full-window glow mesh would also
        // paint its transparent hover and reflection margins.
        let corner = self.frost_corner;
        let glow = if frost_whole { self.glow } else { None };
        let glow_strength = crate::frost::glow_strength();
        let full = self.ctx.run_ui(raw, |ui| {
            if let (Some(id), true) = (frost, frost_whole) {
                let rect = ui.max_rect();
                let win = [rect.width(), rect.height()];
                if corner > 0.5 {
                    // Geometry, not texture alpha: the blur is captured at 25%,
                    // so an alpha mask baked there is a few texels and turns
                    // into a staircase once upscaled.
                    ui.painter()
                        .add(crate::frost::round::image(rect, corner, id, win));
                } else {
                    ui.painter().image(
                        id,
                        rect,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                }
                if glow_strength > 0.0 {
                    if let Some(field) = glow {
                        // Clip the glow with the same outline; a square mesh
                        // would repaint the transparent corners.
                        let mesh = if corner > 0.5 {
                            let points = crate::frost::round::outline(rect, corner);
                            crate::frost::round::fan(rect, &points, |p| {
                                let u = (p.x - rect.left()) / win[0].max(1.0);
                                let v = (p.y - rect.top()) / win[1].max(1.0);
                                (
                                    egui::epaint::WHITE_UV,
                                    crate::frost::glow::overlay(field.at(u, v), glow_strength),
                                )
                            })
                        } else {
                            crate::frost::glow::mesh(rect, field, glow_strength)
                        };
                        ui.painter().add(egui::epaint::Shape::mesh(mesh));
                    }
                }
            }
            build(ui);
        });

        // Clipboard commands are the only way egui asks the integration to
        // write; without this loop Ctrl+C copies into nowhere. Other commands
        // are dropped on purpose: Windows has no PRIMARY selection, so honoring
        // `TextSelectionSettled` would clobber the user's clipboard every time
        // they drag over a label, and `CopyImage` / `OpenUrl` have no caller in
        // this UI yet.
        for command in &full.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                crate::clipboard::set_text(text);
            }
        }

        // `SmokeFx::paint` produced a view inside `run_ui`; register it now,
        // before the render pass samples the texture. First frame has no id yet
        // and is skipped; from then on the same texture object is refreshed.
        if let Some(layer) = &self.smoke {
            if let Ok(mut l) = layer.lock() {
                if let Some(view) = &l.view {
                    let id = self.shaders.register(&mut self.renderer, view, l.id);
                    l.id = Some(id);
                }
            }
        }

        // `repaint_delay` is how long egui wants to wait before the next
        // frame: `Duration::MAX` means it asked for none, so the caller may
        // sleep until an event arrives.
        let delay = full
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map_or(Duration::MAX, |v| v.repaint_delay);
        let cursor = full.platform_output.cursor_icon;

        let egui::FullOutput {
            shapes,
            pixels_per_point,
            mut textures_delta,
            ..
        } = full;

        let jobs = self.ctx.tessellate(shapes, pixels_per_point);
        for (id, deltas) in &textures_delta.set {
            for delta in deltas {
                self.renderer
                    .update_texture(&gpu.device, &gpu.queue, *id, delta);
            }
        }

        let screen = ScreenDescriptor {
            size_in_pixels: [self.size.0, self.size.1],
            pixels_per_point,
        };
        let mut encoder =
            gpu.device
                .create_command_encoder(&egui_wgpu::wgpu::CommandEncoderDescriptor {
                    label: Some("nooksill-frame"),
                });
        let buffers =
            self.renderer
                .update_buffers(&gpu.device, &gpu.queue, &mut encoder, &jobs, &screen);

        let offscreen = self.offscreen.as_ref().expect("targets ensured above");
        {
            // With MSAA the color goes into the multisampled texture and the
            // hardware resolves it into the offscreen texture; without MSAA
            // `color_target()` points both views at the same texture.
            let (color, resolve) = offscreen.color_target();
            let mut pass = encoder
                .begin_render_pass(&egui_wgpu::wgpu::RenderPassDescriptor {
                    label: Some("nooksill"),
                    color_attachments: &[Some(egui_wgpu::wgpu::RenderPassColorAttachment {
                        view: color,
                        resolve_target: resolve,
                        depth_slice: None,
                        ops: egui_wgpu::wgpu::Operations {
                            // Transparent clear: alpha = 0 is what lets the
                            // desktop show through the layered window.
                            load: egui_wgpu::wgpu::LoadOp::Clear(
                                egui_wgpu::wgpu::Color::TRANSPARENT,
                            ),
                            store: egui_wgpu::wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();
            self.renderer.render(&mut pass, &jobs, &screen);
        }
        offscreen.copy_to_buffer(&mut encoder);
        gpu.queue
            .submit(buffers.into_iter().chain([encoder.finish()]));

        // Official egui-wgpu order: free after submit, then clear the delta.
        // Skipping the free leaks the texture and makes the next `run` see a
        // delta it never applied.
        for id in &textures_delta.free {
            self.renderer.free_texture(id);
        }
        textures_delta.clear();

        // Drives both the loop's draw decision and its sleep timeout.
        self.next_repaint = repaint_deadline(delay, Instant::now());
        FrameOutcome {
            cursor,
            repaint_delay: delay,
        }
    }
}
