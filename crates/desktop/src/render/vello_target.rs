//! Renderer bridge: the engine's `draw` recorded into a `vello_gpu::Scene` and rendered
//! into an offscreen `Rgba8Unorm` texture on the shared device. egui samples the same
//! texture (registered as a native texture), so nothing is copied through the CPU.
use fagent_engine_wasm::{draw, Model, View};
use fagent_paint_vello::vello_common::paint::{ImageSource, TextureRegion};
use fagent_paint_vello::vello_common::TextureId;
use fagent_paint_vello::{GpuPainter, GpuText, Image};

/// Vello writes sRGB-encoded premultiplied values: a non-sRGB format, which is also the
/// format egui-wgpu expects for native textures.
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub struct VelloTarget {
    renderer: vello_gpu::Renderer,
    resources: vello_gpu::Resources,
    bindings: vello_gpu::TextureBindings,
    scene: vello_gpu::Scene,
    texture: Option<wgpu::Texture>,
    view: Option<wgpu::TextureView>,
    next_texture: u64,
}

/// Minimum side of `vello_gpu`'s intermediate layer textures (its default is 512, which
/// it only grows to fit the largest layer drawn so far). With hundreds to thousands of
/// clip layers in view (the fixture between about 5% and 45% zoom), 512 px pages force
/// many render rounds per frame until a larger zoom happens to grow them; 2048 px pages
/// batch them from the first frame. See `docs/DESKTOP.md` "Zoom band".
const LAYER_TEXTURE_MIN: u16 = 2048;

impl VelloTarget {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let mut memory = vello_gpu::MemorySettings::default();
        memory.layers_config.min_texture_size = vello_gpu::SizeU16::new(LAYER_TEXTURE_MIN);
        let (renderer, resources) = vello_gpu::Renderer::new_with(
            device,
            queue,
            &vello_gpu::RenderTargetConfig {
                format: FORMAT,
                width: 1,
                height: 1,
            },
            vello_gpu::RenderSettings::default().with_memory_settings(memory),
        );
        Self {
            renderer,
            resources,
            bindings: vello_gpu::TextureBindings::new(),
            scene: vello_gpu::Scene::new(1, 1),
            texture: None,
            view: None,
            next_texture: 1,
        }
    }

    /// Premultiplied RGBA8 uploaded as a sampled texture the encoder can draw. The returned ID
    /// releases it again ([`VelloTarget::release_image`]).
    pub fn upload_image(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> (Image, TextureId) {
        let id = TextureId(self.next_texture);
        self.next_texture += 1;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("board image"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            texture.size(),
        );
        self.bindings
            .insert(id, texture.create_view(&Default::default()));
        let image = Image {
            source: ImageSource::external_texture(id, TextureRegion::Full, true),
            width,
            height,
        };
        (image, id)
    }

    pub fn release_image(&mut self, id: TextureId) {
        self.bindings.remove(id);
    }

    /// Size of the current target texture in device px.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.texture.as_ref().map(|t| (t.width(), t.height()))
    }

    /// Recreates the target when the size changed; true when a new texture was made.
    pub fn ensure_size(&mut self, device: &wgpu::Device, width: u32, height: u32) -> bool {
        let (width, height) = (width.clamp(1, 8192), height.clamp(1, 8192));
        if self.size() == Some((width, height)) {
            return false;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("board target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        self.view = Some(texture.create_view(&Default::default()));
        self.texture = Some(texture);
        true
    }

    /// Releases the target texture (hidden window); the renderer and images stay.
    pub fn release(&mut self) {
        self.view = None;
        self.texture = None;
    }

    pub fn view(&self) -> Option<&wgpu::TextureView> {
        self.view.as_ref()
    }

    /// Encodes the board for `view` and submits its rendering into the target.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        model: &mut Model,
        view: &View,
    ) -> Result<(), String> {
        let (Some(target), Some((w, h))) = (self.view.as_ref(), self.size()) else {
            return Err("no render target".into());
        };
        self.scene.reset_and_resize(w as u16, h as u16);
        let mut painter = GpuPainter {
            scene: &mut self.scene,
            resources: &mut self.resources,
            // Outline paths, as the browser engine: the glyph atlas fails the parity gate.
            text: GpuText::Outlines,
        };
        draw(&mut painter, model, view);
        let mut encoder = device.create_command_encoder(&Default::default());
        self.renderer
            .render(
                &self.scene,
                &mut self.resources,
                &mut encoder,
                vello_gpu::RenderTarget {
                    view: target,
                    depth_view: None,
                },
                &self.bindings,
                vello_gpu::RenderOptions::default(),
            )
            .map_err(|e| format!("render: {e:?}"))?;
        queue.submit([encoder.finish()]);
        Ok(())
    }
}
