//! Drawing: the board through Vello into an offscreen texture, only when what it shows
//! changed, and the egui shell over it into any target view, on one device and queue.
use crate::{board::Camera, tab::Tab};
use egui::TextureId;
use fagent_paint_core::DecodedImage;
use fagent_paint_vello::{vello_common::TextureId as ImageId, Image};
use std::time::{Duration, Instant};

mod gpu;
mod vello_target;

pub use gpu::{instance, Gpu};
use vello_target::VelloTarget;

/// While frames keep arriving, the board is redrawn for them at most this often; camera moves
/// are always drawn.
const LOADING_REDRAW: Duration = Duration::from_millis(100);

/// What the board texture shows.
#[derive(Clone, PartialEq)]
struct Shown {
    project: String,
    content: u64,
    view: BoardView,
}

/// How the active tab is drawn into the canvas.
#[derive(Clone, Copy, PartialEq)]
pub struct BoardView {
    pub camera: Camera,
    /// Canvas size in device pixels.
    pub size: (u32, u32),
    pub pixels_per_point: f64,
    /// `crate::lod::collapse_below_px`.
    pub collapse_below_px: f64,
}

pub struct Painter {
    egui: egui_wgpu::Renderer,
    vello: VelloTarget,
    board: TextureId,
    shown: Option<Shown>,
    drawn_at: Instant,
    /// Board draws since launch.
    pub draws: usize,
}

impl Painter {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let mut egui = egui_wgpu::Renderer::new(&gpu.device, format, Default::default());
        let mut vello = VelloTarget::new(&gpu.device, &gpu.queue);
        vello.ensure_size(&gpu.device, 1, 1);
        let view = vello.view().expect("a target was just created");
        let board = egui.register_native_texture(&gpu.device, view, wgpu::FilterMode::Nearest);
        Self {
            egui,
            vello,
            board,
            shown: None,
            drawn_at: Instant::now(),
            draws: 0,
        }
    }

    /// The board as an egui texture; its ID never changes.
    pub fn board(&self) -> TextureId {
        self.board
    }

    pub fn upload(&mut self, gpu: &Gpu, image: &DecodedImage) -> (Image, ImageId) {
        let (width, height) = (image.width, image.height);
        self.vello
            .upload_image(&gpu.device, &gpu.queue, &image.rgba, width, height)
    }

    pub fn release_image(&mut self, image: ImageId) {
        self.vello.release_image(image);
    }

    fn resize_board(&mut self, gpu: &Gpu, size: (u32, u32)) {
        if self.vello.ensure_size(&gpu.device, size.0, size.1) {
            let view = self.vello.view().expect("a target was just created");
            self.egui.update_egui_texture_from_wgpu_texture(
                &gpu.device,
                view,
                wgpu::FilterMode::Nearest,
                self.board,
            );
        }
    }

    /// Hidden window: the board texture shrinks to 1 × 1; models and images are kept.
    pub fn release_board(&mut self, gpu: &Gpu) {
        self.vello.release();
        self.resize_board(gpu, (1, 1));
        self.shown = None;
    }

    /// Draws `tab` when its camera, canvas or content changed. Returns true when a change was
    /// put off (see [`LOADING_REDRAW`]) and another frame is needed.
    pub fn draw_board(&mut self, gpu: &Gpu, tab: &mut Tab, view: BoardView) -> bool {
        let next = Shown {
            project: tab.project.clone(),
            content: tab.content,
            view,
        };
        if self.shown.as_ref() == Some(&next) {
            return false;
        }
        let only_content = self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.project == next.project && shown.view == next.view);
        if only_content && tab.has_work() && self.drawn_at.elapsed() < LOADING_REDRAW {
            return true;
        }
        self.resize_board(gpu, view.size);
        let BoardView {
            camera,
            size,
            pixels_per_point,
            collapse_below_px,
        } = view;
        let device_view = camera.view(pixels_per_point, size, collapse_below_px);
        let drawn = self
            .vello
            .render(&gpu.device, &gpu.queue, &mut tab.model, &device_view);
        if let Err(error) = drawn {
            eprintln!("board: {error}");
        }
        // Also after an error: the same scene would fail again on every frame.
        self.shown = Some(next);
        self.drawn_at = Instant::now();
        self.draws += 1;
        false
    }

    /// Applies egui's texture changes. egui sends each one once, so this runs for every egui
    /// pass, whether or not it can be painted.
    pub fn textures(&mut self, gpu: &Gpu, delta: &egui::TexturesDelta) {
        for (id, deltas) in &delta.set {
            for delta in deltas {
                self.egui
                    .update_texture(&gpu.device, &gpu.queue, *id, delta);
            }
        }
    }

    /// Frees what the pass no longer uses, after it was painted (or skipped).
    pub fn free_textures(&mut self, mut delta: egui::TexturesDelta) {
        for id in &delta.free {
            self.egui.free_texture(id);
        }
        // egui checks that no delta is dropped unapplied.
        delta.clear();
    }

    /// Paints tessellated egui output into `target` of `size` device pixels.
    pub fn paint(
        &mut self,
        gpu: &Gpu,
        target: &wgpu::TextureView,
        size: [u32; 2],
        jobs: &[egui::ClippedPrimitive],
        pixels_per_point: f32,
    ) {
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point,
        };
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let extra = self
            .egui
            .update_buffers(&gpu.device, &gpu.queue, &mut encoder, jobs, &screen);
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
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
    }
}
