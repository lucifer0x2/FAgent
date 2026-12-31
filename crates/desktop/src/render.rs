//! Drawing: the board through Vello into a texture (`board`), and the egui shell with that
//! texture in it into any target view, on one device and queue.
use crate::{guard::Fault, tab::Tab};
use fagent_paint_core::DecodedImage;
use fagent_paint_vello::{vello_common::TextureId as ImageId, Image};

mod board;
mod gpu;
mod picture;
mod pictures;
mod sheet;
mod shrink;
pub mod threads;
mod vello_target;

pub use board::{BoardView, Draws};
pub use gpu::{instance, Gpu};
pub(crate) use picture::board as board_picture;
pub use pictures::Wake;

pub(crate) use vello_target::WIDEST_BLUR;

use board::BoardPainter;
use picture::Picture;
use vello_target::VelloTarget;

pub struct Painter {
    /// Also keeps the board's [`Picture`].
    egui: egui_wgpu::Renderer,
    board: BoardPainter,
}

impl Painter {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let mut egui = egui_wgpu::Renderer::new(&gpu.device, format, Default::default());
        let mut vello = VelloTarget::new(&gpu.device, &gpu.queue);
        vello.ensure_size(&gpu.device, 1, 1);
        let view = vello.view().expect("a target was just created");
        let picture = Picture::new(&gpu.device, format, view);
        egui.callback_resources.insert(picture);
        Self {
            egui,
            board: BoardPainter::new(&gpu.device, vello),
        }
    }

    /// Puts `image` on the GPU, averaged down where a side is longer than `most` or than a texture can be.
    pub fn upload(&mut self, gpu: &Gpu, image: &DecodedImage, most: u32) -> (Image, ImageId) {
        let most = most.min(gpu.device.limits().max_texture_dimension_2d);
        let smaller = shrink::to_fit(image, most);
        let pixels = smaller.as_ref().unwrap_or(image);
        let (width, height) = (pixels.width, pixels.height);
        let (uploaded, id) =
            self.board
                .vello
                .upload_image(&gpu.device, &gpu.queue, &pixels.rgba, width, height);
        (uploaded.stretched(image.width, image.height), id)
    }

    pub fn release_image(&mut self, image: ImageId) {
        self.board.vello.release_image(image);
    }

    /// How many images and pictures there are. They are gone afterwards.
    #[cfg(test)]
    pub fn images(&mut self) -> usize {
        self.board.vello.drain_images()
    }

    /// Has `wake` called, from another thread, when a picture is done that the board shows. Without it a
    /// draw waits for all it needs, as nobody would draw them afterwards.
    pub fn wake_with(&mut self, wake: Wake) {
        self.board.pictures.wake_with(wake);
    }

    /// Whether pictures are still being made.
    pub fn is_making(&self) -> bool {
        !self.board.pictures.is_idle()
    }

    fn board(&mut self) -> (&mut BoardPainter, &mut Picture) {
        let picture = self.egui.callback_resources.get_mut();
        (&mut self.board, picture.expect("made with the painter"))
    }

    /// Hidden window: the board texture shrinks to 1 × 1; models and images are kept.
    pub fn release_board(&mut self, gpu: &Gpu) {
        let (board, picture) = self.board();
        board.release(gpu, picture);
    }

    /// Draws what changed of `tab` in `view`. True when drawing it again would show more: there was no time
    /// for some pictures that effects need. Frees the images it has no more.
    pub fn draw_board(&mut self, gpu: &Gpu, tab: &mut Tab, view: BoardView) -> bool {
        tab.reach(Fault::Drawing);
        for image in tab.take_released() {
            self.release_image(image);
        }
        let (board, picture) = self.board();
        board.draw(gpu, picture, tab, view)
    }

    /// Says how many bytes of pictures for effects the tabs have that are not in front: with those there is less room
    /// for what is made ahead.
    pub fn pictures_elsewhere(&mut self, bytes: usize) {
        self.board.elsewhere = bytes;
    }

    /// Uses another number of threads for the board than the default, to measure them.
    pub fn set_strip_threads(&mut self, threads: usize) {
        self.board.vello.set_strip_threads(threads);
    }

    /// How often the board was drawn since launch.
    pub fn draws(&self) -> Draws {
        self.board.draws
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
        self.board.vello.empty_bin();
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

#[cfg(test)]
mod alpha_tests;
#[cfg(test)]
mod box_tests;
#[cfg(test)]
mod depth_tests;
#[cfg(test)]
mod effect_tests;
#[cfg(test)]
mod glass_tests;
#[cfg(test)]
mod strip_tests;
#[cfg(test)]
pub(crate) mod tests;
