//! Renderer bridge: the engine's `draw` recorded into a `vello_gpu::Scene` and rendered
//! into an offscreen `Rgba8Unorm` texture on the shared device, whole or a part at a time. The
//! window shows the same texture (`picture`), so nothing is copied through the CPU.
use fagent_engine_wasm::{draw, Model, View};
use fagent_paint_vello::vello_common::{
    geometry::RectU16,
    paint::{ImageSource, TextureRegion},
    peniko::color::AlphaColor,
    TextureId,
};
use fagent_paint_vello::{GpuPainter, GpuText, Image};

/// Vello writes sRGB-encoded premultiplied values: a non-sRGB format, like the window's.
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub struct VelloTarget {
    renderer: vello_gpu::Renderer,
    resources: vello_gpu::Resources,
    bindings: vello_gpu::TextureBindings,
    scene: vello_gpu::Scene,
    texture: Option<wgpu::Texture>,
    view: Option<wgpu::TextureView>,
    /// As large as the texture. Lets the renderer draw opaque parts first, front to back, so what
    /// they hide is not computed.
    pub(super) depth: Option<wgpu::TextureView>,
    next_texture: u64,
    /// [`COVERAGE_MAX`].
    pub(super) coverage_max: usize,
}

/// Minimum side of `vello_gpu`'s intermediate layer textures (its default is 512, which
/// it only grows to fit the largest layer drawn so far). With hundreds to thousands of
/// clip layers in view (the fixture between about 5% and 45% zoom), 512 px pages force
/// many render rounds per frame until a larger zoom happens to grow them; 2048 px pages
/// batch them from the first frame. See `docs/DESKTOP.md` "Zoom band".
const LAYER_TEXTURE_MIN: u16 = 2048;

/// And their maximum. A scene with a larger layer is not drawn at all, and a filter's is larger
/// than the view by what it blurs: at 800% a common shadow over a 4K window needs 4,736 px, more
/// than the default of 4096.
const LAYER_TEXTURE_MAX: u16 = 8192;

/// A view with more bytes of coverage is drawn in parts, because the GPU would find some of it in
/// the wrong place: 4 million columns, up to which their middles have a bit to spare in an `f32`. A
/// 4K view of nothing but the smallest text has 28 MiB, 30,000 nodes with every detail have 9.
pub(super) const COVERAGE_MAX: usize = 16 << 20;

/// Parts are not divided further below this many pixels.
const SMALLEST_PART: f64 = 256.0;

impl VelloTarget {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let mut memory = vello_gpu::MemorySettings::default();
        memory.layers_config.min_texture_size = vello_gpu::SizeU16::new(LAYER_TEXTURE_MIN);
        memory.layers_config.max_texture_size = vello_gpu::SizeU16::new(LAYER_TEXTURE_MAX);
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
        let mut target = Self {
            renderer,
            resources,
            bindings: vello_gpu::TextureBindings::new(),
            scene: vello_gpu::Scene::new(1, 1),
            texture: None,
            view: None,
            depth: None,
            next_texture: 1,
            coverage_max: COVERAGE_MAX,
        };
        target.set_strip_threads(super::threads::count());
        target
    }

    /// Threads that generate the board's strips besides the one that draws.
    pub fn set_strip_threads(&mut self, threads: usize) {
        self.scene
            .set_strip_threads(threads, crate::platform::with_the_window);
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
        self.depth = Some(
            self.renderer
                .create_depth_texture_view(&vello_gpu::RenderSize {
                    width: width as u16,
                    height: height as u16,
                }),
        );
        self.texture = Some(texture);
        true
    }

    /// Releases the target texture (hidden window); the renderer and images stay.
    pub fn release(&mut self) {
        self.view = None;
        self.depth = None;
        self.texture = None;
    }

    pub fn view(&self) -> Option<&wgpu::TextureView> {
        self.view.as_ref()
    }

    /// Encodes the board for `view` and submits its rendering into the target: over the
    /// rectangle of its size `at` that point, or over a cleared target.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        model: &mut Model,
        view: &View,
        at: Option<(i32, i32)>,
    ) -> Result<(), String> {
        let size = (view.width as u16, view.height as u16);
        self.scene.reset_and_resize(size.0, size.1);
        let mut painter = GpuPainter {
            scene: &mut self.scene,
            resources: &mut self.resources,
            // Outline paths, as the browser engine: the glyph atlas fails the parity gate.
            text: GpuText::Outlines,
        };
        draw(&mut painter, model, view);
        self.scene.flush();
        let divisible = view.width.max(view.height) > SMALLEST_PART;
        if self.scene.coverage_bytes() > self.coverage_max && divisible {
            return self.render_halves(device, queue, model, view, at);
        }
        let mut options = vello_gpu::RenderOptions::default();
        let rects;
        if let Some((x, y)) = at {
            options.offset = (x, y);
            let (x, y) = (x as u16, y as u16);
            rects = [RectU16::new(x, y, x + size.0, y + size.1)];
            options.target_init = vello_gpu::TargetInit::Clear(vello_gpu::ClearSettings::Rects {
                color: AlphaColor::TRANSPARENT,
                rects: &rects,
            });
        }
        let drawn = self.submit(device, queue, options);
        if drawn.is_err() {
            // What was there before is another part of the board.
            self.scene.reset();
            self.submit(device, queue, options)?;
        }
        drawn
    }

    /// [`vello_gpu::Scene::strip_batches`] of what was drawn last.
    #[cfg(test)]
    pub fn strip_batches(&self) -> (usize, usize) {
        self.scene.strip_batches()
    }

    /// Of what was drawn last.
    #[cfg(test)]
    pub fn coverage(&self) -> usize {
        self.scene.coverage_bytes()
    }

    /// [`VelloTarget::render`] in two parts.
    fn render_halves(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        model: &mut Model,
        view: &View,
        at: Option<(i32, i32)>,
    ) -> Result<(), String> {
        let (mut first, mut second) = (*view, *view);
        let (mut x, mut y) = at.unwrap_or_default();
        if view.width > view.height {
            first.width = (view.width / 2.0).floor();
            second.width -= first.width;
            second.tx -= first.width;
            x += first.width as i32;
        } else {
            first.height = (view.height / 2.0).floor();
            second.height -= first.height;
            second.ty -= first.height;
            y += first.height as i32;
        }
        // Without a place the first one clears the whole target.
        let first = self.render(device, queue, model, &first, at);
        first.and(self.render(device, queue, model, &second, Some((x, y))))
    }

    /// Renders the scene into the target.
    fn submit(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        options: vello_gpu::RenderOptions<'_>,
    ) -> Result<(), String> {
        let view = self.view.as_ref().ok_or("no render target")?;
        // Clearing all of it costs more than it saves for a part of the target.
        let whole = matches!(
            options.target_init,
            vello_gpu::TargetInit::Clear(vello_gpu::ClearSettings::Viewport { .. })
        );
        let target = vello_gpu::RenderTarget {
            view,
            depth_view: self.depth.as_ref().filter(|_| whole),
        };
        let mut encoder = device.create_command_encoder(&Default::default());
        self.renderer
            .render(
                &self.scene,
                &mut self.resources,
                &mut encoder,
                target,
                &self.bindings,
                options,
            )
            .map_err(|e| format!("render: {e:?}"))?;
        queue.submit([encoder.finish()]);
        Ok(())
    }
}
