//! One window frame: the board (Vello into its target, only when the tab, camera or
//! canvas size changed) and then egui (tessellated, drawn into the surface texture on the
//! same device and queue). The board target is registered once as an egui native
//! texture and re-pointed when it is recreated.
use crate::frame_log::FrameTimes;
use crate::gpu::Gpu;
use crate::tabs::{Camera, Tabs};
use crate::vello_target::{ms, VelloTarget};
use egui::TextureId;
use fagent_engine_wasm::View;
use std::time::Instant;

const CLEAR: wgpu::Color = wgpu::Color {
    r: 0.81,
    g: 0.84,
    b: 0.88,
    a: 1.0,
};

/// What the board target currently shows.
#[derive(Clone, Copy, PartialEq)]
pub struct Shown {
    pub tab: usize,
    pub camera: Camera,
    pub size: (u32, u32),
    pub ppp: f64,
}

impl Shown {
    pub fn view(&self) -> View {
        self.camera.view(self.ppp, self.size)
    }
}

pub struct Painter {
    egui: egui_wgpu::Renderer,
    pub vello: VelloTarget,
    board: TextureId,
    pub shown: Option<Shown>,
    pub draws: usize,
    /// CPU time of the last board draw: `draw` encode + `vello_gpu` render + submit
    /// (GPU completion is not waited for; `--parity` measures that).
    pub last_draw_ms: f64,
    /// Board target textures created since launch (the first 1 × 1 included).
    pub reallocs: usize,
    /// Timings of the frame being drawn (`--frame-log`).
    pub times: FrameTimes,
}

impl Painter {
    pub fn new(gpu: &Gpu, surface_format: wgpu::TextureFormat, layer_texture_min: u16) -> Self {
        let mut egui = egui_wgpu::Renderer::new(&gpu.device, surface_format, Default::default());
        let mut vello = VelloTarget::new(&gpu.device, &gpu.queue, layer_texture_min);
        vello.ensure_size(&gpu.device, 1, 1);
        let board = egui.register_native_texture(
            &gpu.device,
            vello.view().expect("board target"),
            wgpu::FilterMode::Nearest,
        );
        Self {
            egui,
            vello,
            board,
            shown: None,
            draws: 0,
            last_draw_ms: 0.0,
            reallocs: 1,
            times: FrameTimes::default(),
        }
    }

    pub fn board_texture(&self) -> TextureId {
        self.board
    }

    fn resize_board(&mut self, gpu: &Gpu, size: (u32, u32)) {
        if self.vello.ensure_size(&gpu.device, size.0, size.1) {
            self.reallocs += 1;
            let view = self.vello.view().expect("board target");
            self.egui.update_egui_texture_from_wgpu_texture(
                &gpu.device,
                view,
                wgpu::FilterMode::Nearest,
                self.board,
            );
        }
    }

    /// Hidden window: the board target shrinks to 1 × 1 (egui's bind group no longer
    /// holds the full-size texture); models, cameras and images are kept.
    pub fn release(&mut self, gpu: &Gpu) {
        self.vello.release();
        self.resize_board(gpu, (1, 1));
        self.shown = None;
    }

    /// Draws the active tab into the board target when what it shows changed.
    pub fn update_board(&mut self, gpu: &Gpu, tabs: &mut Tabs, canvas: egui::Rect, ppp: f64) {
        let size = (
            (f64::from(canvas.width()) * ppp).round().max(1.0) as u32,
            (f64::from(canvas.height()) * ppp).round().max(1.0) as u32,
        );
        let Some(tab) = tabs.list.get_mut(tabs.active) else {
            return;
        };
        let next = Shown {
            tab: tabs.active,
            camera: tab.camera,
            size,
            ppp,
        };
        if self.shown == Some(next) {
            return;
        }
        self.resize_board(gpu, size);
        let t = Instant::now();
        match self
            .vello
            .render(&gpu.device, &gpu.queue, &mut tab.model, &next.view())
        {
            Ok((_, timing)) => {
                self.times.board = Some((timing.encode_ms, timing.submit_ms));
                self.draws += 1;
                self.last_draw_ms = ms(t.elapsed());
                self.shown = Some(next);
            }
            Err(e) => eprintln!("board draw: {e}"),
        }
    }

    /// Tessellated egui output into the surface texture, then present. egui sends each
    /// texture update and free once, so both are applied whether or not a surface texture
    /// is available. Returns true when the frame was skipped and should be redrawn.
    pub fn paint(
        &mut self,
        gpu: &Gpu,
        surface: &wgpu::Surface<'_>,
        config: &wgpu::SurfaceConfiguration,
        jobs: &[egui::ClippedPrimitive],
        textures: &egui::TexturesDelta,
        ppp: f32,
    ) -> Result<bool, String> {
        for (id, deltas) in &textures.set {
            for delta in deltas {
                self.egui
                    .update_texture(&gpu.device, &gpu.queue, *id, delta);
            }
        }
        let result = self.present(gpu, surface, config, jobs, ppp);
        for id in &textures.free {
            self.egui.free_texture(id);
        }
        result
    }

    fn present(
        &mut self,
        gpu: &Gpu,
        surface: &wgpu::Surface<'_>,
        config: &wgpu::SurfaceConfiguration,
        jobs: &[egui::ClippedPrimitive],
        ppp: f32,
    ) -> Result<bool, String> {
        let t = Instant::now();
        let acquired = surface.get_current_texture();
        self.times.acquire_ms = ms(t.elapsed());
        let frame = match acquired {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                surface.configure(&gpu.device, config);
                return Ok(true);
            }
            // Occluded or timed out: skip; the window redraws when it is exposed again.
            wgpu::CurrentSurfaceTexture::Occluded | wgpu::CurrentSurfaceTexture::Timeout => {
                return Ok(false);
            }
            other => return Err(format!("surface: {other:?}")),
        };
        let target = frame.texture.create_view(&Default::default());
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [config.width, config.height],
            pixels_per_point: ppp,
        };
        let t = Instant::now();
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let extra = self
            .egui
            .update_buffers(&gpu.device, &gpu.queue, &mut encoder, jobs, &screen);
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(CLEAR),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();
            self.egui.render(&mut pass, jobs, &screen);
        }
        gpu.queue
            .submit(extra.into_iter().chain([encoder.finish()]));
        self.times.egui_ms = ms(t.elapsed());
        let t = Instant::now();
        gpu.queue.present(frame);
        self.times.present_ms = ms(t.elapsed());
        Ok(false)
    }
}
