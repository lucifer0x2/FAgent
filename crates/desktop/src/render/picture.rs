//! The board's texture inside the egui pass. egui's own images are placed before the board is
//! drawn; this one is placed when it is painted, by whole texels.
use egui::{Rect, Shape};
use egui_wgpu::{Callback, CallbackResources, CallbackTrait};

/// The board as it was last drawn, over `canvas`.
pub fn board(canvas: Rect) -> Shape {
    Callback::new_paint_callback(canvas, Board).into()
}

struct Board;

impl CallbackTrait for Board {
    fn paint(
        &self,
        _: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        if let Some(picture) = resources.get::<Picture>() {
            pass.set_pipeline(&picture.pipeline);
            pass.set_bind_group(0, &picture.texture, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

/// Lives in egui's callback resources.
pub struct Picture {
    pipeline: wgpu::RenderPipeline,
    /// `place` of the shader.
    place: wgpu::Buffer,
    texture: wgpu::BindGroup,
}

impl Picture {
    /// `format` is the window's: not an sRGB one, as egui prefers.
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        board: &wgpu::TextureView,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("picture.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("board picture"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("corner"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("pixel"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let place = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("board place"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            texture: bind(device, &pipeline, board, &place),
            pipeline,
            place,
        }
    }

    /// Shows another texture.
    pub fn show(&mut self, device: &wgpu::Device, board: &wgpu::TextureView) {
        self.texture = bind(device, &self.pipeline, board, &self.place);
    }

    /// Puts `texel` under the window's pixel `at`, for a view of `size` pixels.
    pub fn place(&self, queue: &wgpu::Queue, texel: (i32, i32), at: (i32, i32), size: (u32, u32)) {
        let end = (at.0 + size.0 as i32, at.1 + size.1 as i32);
        let place = [texel.0 - at.0, texel.1 - at.1, end.0, end.1];
        let bytes: Vec<u8> = place.into_iter().flat_map(i32::to_ne_bytes).collect();
        queue.write_buffer(&self.place, 0, &bytes);
    }
}

fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    board: &wgpu::TextureView,
    place: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("board picture"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(board),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: place.as_entire_binding(),
            },
        ],
    })
}
