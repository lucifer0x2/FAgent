//! Renderer bridge: the engine's `draw` recorded into a `vello_gpu::Scene` and rendered
//! into an offscreen `Rgba8Unorm` texture on the shared device, whole or a part at a time. The
//! window shows the same texture (`picture`), so nothing is copied through the CPU.
use super::sheet::CELL;
use fagent_engine_wasm::{draw, take_pictures, Model, View, PICTURES_KEPT};
use fagent_paint_vello::vello_common::{
    geometry::RectU16,
    paint::{ImageSource, TextureRegion},
    peniko::color::AlphaColor,
    TextureId,
};
use fagent_paint_vello::{shelf_id, Bin, GpuPainter, GpuText, Image, Keep, Making, Shelf};
use std::borrow::Cow;
use std::sync::Arc;
use vello_gpu::{IntermediateTextureError, RenderError};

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
    /// they hide is not computed. It takes no memory on GPUs that keep it in their tiles; the
    /// renderer then has another one for scenes with several passes over the texture.
    pub(super) depth: Option<wgpu::TextureView>,
    next_texture: u64,
    /// Of the pictures that effects need ([`Shelf`]).
    shelf: u64,
    bin: Arc<Bin>,
    /// Bytes of layer textures that the scenes of this frame needed, the most of them.
    layers_needed: u64,
    layers_unneeded: Unneeded,
    /// The same for the renderer's own depth texture.
    depth_needed: u64,
    depth_unneeded: Unneeded,
    /// Layers of everything drawn since launch.
    pub(super) layers: usize,
    /// [`COVERAGE_MAX`].
    pub(super) coverage_max: usize,
    /// How often a view was divided.
    #[cfg(test)]
    pub(super) divided: usize,
    #[cfg(test)]
    freed: usize,
}

/// Minimum side of `vello_gpu`'s intermediate layer textures (its default is 512, which
/// it only grows to fit the largest layer drawn so far). With hundreds to thousands of
/// clip layers in view (the fixture between about 5% and 45% zoom), 512 px pages force
/// many render rounds per frame until a larger zoom happens to grow them; 2048 px pages
/// batch them from the first frame. See `docs/DESKTOP.md` "Zoom band".
const LAYER_TEXTURE_MIN: u16 = 2048;

/// And their maximum. It holds a layer over a 5K window; a scene that needs a larger one, as the
/// filter of a wide blur far zoomed in, is drawn in parts.
const LAYER_TEXTURE_MAX: u16 = 6144;

/// Standard deviation of a blur, in device px, that the filter does not get. It needs about nine
/// of them more than what is drawn: with this one, parts of 256 px still fit
/// [`LAYER_TEXTURE_MAX`]. The next zoom band may have √2 of it.
pub const WIDEST_BLUR: f64 = 400.0;

/// Layer textures of up to this many bytes are kept: three that hold a 4K view.
const LAYERS_KEPT: u64 = 128 << 20;

/// More than that is kept while it is needed, and for this many frames after. So is a depth texture
/// that takes memory next to one that does not.
const FRAMES_KEPT: u32 = 30;

/// Frames since the last one that needed the textures there are.
#[derive(Default)]
struct Unneeded(u32);

impl Unneeded {
    /// Counts a frame. True when the textures were not needed for long enough to be freed.
    fn frame(&mut self, needed: bool) -> bool {
        self.0 = if needed { 0 } else { self.0 + 1 };
        let over = self.0 >= FRAMES_KEPT;
        if over {
            self.0 = 0;
        }
        over
    }
}

/// Why a scene was not drawn.
#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    /// It needs a larger layer than there can be. A part of it may not.
    TooLarge,
    Other(String),
}

/// A view with more bytes of coverage is drawn in parts, because the GPU would find some of it in
/// the wrong place: 4 million columns, up to which their middles have a bit to spare in an `f32`. A
/// 4K view of nothing but the smallest text has 28 MiB, 30,000 nodes with every detail have 9.
pub(super) const COVERAGE_MAX: usize = 16 << 20;

/// Parts are not divided further below this many pixels.
const SMALLEST_PART: f64 = 256.0;

/// Where `side` pixels are divided. Filters blur blocks of pixels, which have to be the same ones
/// in both parts as in the whole.
fn middle(side: f64) -> f64 {
    let cell = f64::from(CELL);
    (side / 2.0 / cell).ceil() * cell
}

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
            shelf: shelf_id(),
            bin: Arc::default(),
            layers_needed: 0,
            layers_unneeded: Unneeded::default(),
            depth_needed: 0,
            depth_unneeded: Unneeded::default(),
            layers: 0,
            coverage_max: COVERAGE_MAX,
            #[cfg(test)]
            divided: 0,
            #[cfg(test)]
            freed: 0,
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

    /// Releases every image and picture; how many there were.
    #[cfg(test)]
    pub fn drain_images(&mut self) -> usize {
        let ids = (1..self.next_texture).map(TextureId);
        ids.filter(|&id| self.bindings.remove(id).is_some()).count()
    }

    /// Pictures that were freed so far.
    #[cfg(test)]
    pub fn freed(&self) -> usize {
        self.freed
    }

    /// Releases the image; whether it was there.
    #[cfg(test)]
    pub fn take_image(&mut self, id: TextureId) -> bool {
        self.bindings.remove(id).is_some()
    }

    /// Puts those of the pictures that were made for `view` on the GPU, `bytes` of them at most
    /// ([`take_pictures`]).
    pub fn take_pictures(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        model: &mut Model,
        view: &View,
        bytes: usize,
    ) -> Making {
        let mut shelf = OnGpu {
            target: self,
            device,
            queue,
        };
        let making = take_pictures(model, view, &mut shelf, (bytes, PICTURES_KEPT));
        // With those that the new ones replace: a board at rest makes no other.
        self.empty_bin();
        making
    }

    /// Frees the pictures that nothing draws any more.
    pub fn empty_bin(&mut self) {
        for id in self.bin.take() {
            self.release_image(id);
            #[cfg(test)]
            {
                self.freed += 1;
            }
        }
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
        let size = vello_gpu::RenderSize {
            width: width as u16,
            height: height as u16,
        };
        let transient = self.renderer.create_transient_depth_texture_view(&size);
        self.depth =
            Some(transient.unwrap_or_else(|| self.renderer.create_depth_texture_view(&size)));
        self.texture = Some(texture);
        true
    }

    /// Releases the target texture (hidden window); the renderer and images stay.
    pub fn release(&mut self) {
        self.view = None;
        self.depth = None;
        self.texture = None;
    }

    /// Releases all that earlier scenes needed. The renderer's pipelines and the images stay. Not
    /// for a lost GPU.
    pub fn shrink(&mut self) {
        self.scene.reset_and_shrink();
        self.renderer.reset_and_shrink(&mut self.resources);
        self.layers_unneeded = Unneeded::default();
        self.depth_unneeded = Unneeded::default();
    }

    /// Bytes of layer textures there are.
    #[cfg(test)]
    pub fn layer_bytes(&self) -> u64 {
        self.renderer.layer_memory().0
    }

    /// Bytes of the renderer's own depth texture, if there is one.
    #[cfg(test)]
    pub fn depth_bytes(&self) -> u64 {
        self.renderer.depth_memory().0
    }

    /// Once per frame: frees large layer textures, and the renderer's own depth texture, some time
    /// after they were needed. Freeing them takes no time, but zooming in and out around them would
    /// make them again and again.
    pub fn trim(&mut self) {
        let (held, _) = self.renderer.layer_memory();
        let needed = std::mem::take(&mut self.layers_needed);
        let needed = held <= LAYERS_KEPT || needed > held / 2;
        if self.layers_unneeded.frame(needed) {
            self.renderer.release_layer_textures();
        }
        let (held, _) = self.renderer.depth_memory();
        let needed = std::mem::take(&mut self.depth_needed);
        if self.depth_unneeded.frame(held == 0 || needed > 0) {
            self.renderer.release_depth_texture();
        }
    }

    pub fn view(&self) -> Option<&wgpu::TextureView> {
        self.view.as_ref()
    }

    /// Encodes the board for `view` and submits its rendering into the target: over the
    /// rectangle of its size `at` that point, or over a cleared target. After a failure there is
    /// nothing.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        model: &mut Model,
        view: &View,
        at: Option<(i32, i32)>,
    ) -> Result<(), Failure> {
        let size = (view.width as u16, view.height as u16);
        self.scene.reset_and_resize(size.0, size.1);
        let mut painter = GpuPainter {
            scene: &mut self.scene,
            resources: &mut self.resources,
            // Outline paths, as the browser engine: the glyph atlas fails the parity gate.
            text: GpuText::Outlines,
        };
        self.layers += draw(&mut painter, model, view).layers;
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
        if drawn == Err(Failure::TooLarge) && divisible {
            // The layers of a part are smaller.
            return self.render_halves(device, queue, model, view, at);
        }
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
    ) -> Result<(), Failure> {
        #[cfg(test)]
        {
            self.divided += 1;
        }
        let (mut first, mut second) = (*view, *view);
        let (mut x, mut y) = at.unwrap_or_default();
        if view.width > view.height {
            first.width = middle(view.width);
            second.width -= first.width;
            second.tx -= first.width;
            x += first.width as i32;
        } else {
            first.height = middle(view.height);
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
    ) -> Result<(), Failure> {
        let missing = || Failure::Other("no render target".into());
        let view = self.view.as_ref().ok_or_else(missing)?;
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
            .map_err(|error| match error {
                RenderError::IntermediateTexture(IntermediateTextureError::TooLarge { .. }) => {
                    Failure::TooLarge
                }
                error => Failure::Other(format!("{error}")),
            })?;
        queue.submit([encoder.finish()]);
        let (_, needed) = self.renderer.layer_memory();
        self.layers_needed = self.layers_needed.max(needed);
        let (_, needed) = self.renderer.depth_memory();
        self.depth_needed = self.depth_needed.max(needed);
        Ok(())
    }
}

/// The board's textures as a place for pictures.
struct OnGpu<'a> {
    target: &'a mut VelloTarget,
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
}

impl Shelf for OnGpu<'_> {
    fn id(&self) -> u64 {
        self.target.shelf
    }

    fn put(
        &mut self,
        rgba: Cow<'_, [u8]>,
        width: u32,
        height: u32,
    ) -> Result<(Image, Keep), String> {
        let target = &mut *self.target;
        let (image, id) = target.upload_image(self.device, self.queue, &rgba, width, height);
        Ok((image, target.bin.keep(id)))
    }
}
