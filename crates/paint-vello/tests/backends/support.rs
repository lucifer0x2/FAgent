//! One picture drawn by both backends: `vello_cpu`, which exports use, and `vello_gpu` on this
//! machine's GPU, which the boards use. Without a GPU the comparison is left out, unless
//! `FAGENT_REQUIRE_GPU` is set.
use fagent_paint_vello::vello_common::kurbo::Affine;
use fagent_paint_vello::vello_common::paint::{ImageSource, TextureRegion};
use fagent_paint_vello::vello_common::peniko::ImageAlphaType;
use fagent_paint_vello::vello_common::TextureId;
use fagent_paint_vello::{
    encode, pixmap_source, EncodeOptions, Image, PaintScene, Painter, Resources,
};
use serde_json::{json, Value};
use std::sync::OnceLock;

/// Something to draw. It is generic over the backend, so it cannot be a closure.
pub trait Picture {
    /// `images` are [`Picture::images`] on this backend.
    fn draw<P: Painter>(&self, p: &mut P, images: Vec<Image>);

    /// Premultiplied RGBA8 pictures it paints with: width, height, pixels.
    fn images(&self) -> Vec<(u32, u32, Vec<u8>)> {
        Vec::new()
    }
}

/// Premultiplied RGBA8.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Pixels of a thousand that may be more than 8 of 255 off: the parity rule of Task 29 allows 5.
pub const PARITY: f64 = 1.0;

/// A scene, drawn by the encoder both backends share.
pub struct Drawn {
    pub scene: PaintScene,
    pub options: EncodeOptions,
    /// Device pixels per px.
    pub scale: f64,
    /// The images that are there: asset, width, height and premultiplied RGBA8.
    pub assets: Vec<(&'static str, u32, u32, Vec<u8>)>,
}

impl Drawn {
    /// `nodes` as a computed scene has them; [`node`] fills in what a test does not care about.
    pub fn new(nodes: Vec<Value>) -> Self {
        Self {
            scene: serde_json::from_value(json!({ "nodes": nodes })).unwrap(),
            options: EncodeOptions::default(),
            scale: 1.0,
            assets: Vec::new(),
        }
    }
}

impl Picture for Drawn {
    fn draw<P: Painter>(&self, p: &mut P, images: Vec<Image>) {
        let camera = Affine::scale(self.scale);
        let mut resources = Resources::new();
        for ((id, ..), image) in self.assets.iter().zip(images) {
            resources.add_image(*id, image);
        }
        if self.scene.nodes.iter().any(|n| n.kind == "text") {
            add_fonts(&mut resources);
        }
        encode(p, &self.scene, &mut resources, camera, self.options);
    }

    fn images(&self) -> Vec<(u32, u32, Vec<u8>)> {
        let assets = self.assets.iter();
        assets
            .map(|(_, w, h, rgba)| (*w, *h, rgba.clone()))
            .collect()
    }
}

/// Noto Sans as `regular` and `bold`: a variable font, whose glyphs overlap themselves. And
/// [`patched`].
fn add_fonts(resources: &mut Resources) {
    let font = include_bytes!("../../../../renderer/fonts/NotoSans.ttf");
    for (id, weight) in [("regular", 400), ("bold", 700)] {
        let manifest = json!({"id":id,"family":"FAgent Noto Sans","weight":weight,"style":"normal",
            "url":"","hash":"bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d"});
        let manifest = serde_json::from_value(manifest).unwrap();
        resources.add_font(&manifest, font).unwrap();
    }
    for (id, font) in patched() {
        let hash = format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(&font));
        let manifest =
            json!({"id":id,"family":id,"weight":400,"style":"normal","url":"","hash":hash});
        let manifest = serde_json::from_value(manifest).unwrap();
        resources.add_font(&manifest, &font).unwrap();
    }
}

#[path = "../../../../fixtures/fonts/patched.rs"]
mod fonts;

/// `digits`, which are as wide as they look without `tnum`, and `graded`, with the axes `GRAD` and
/// `wdth`.
pub fn patched() -> [(&'static str, Vec<u8>); 2] {
    [
        ("digits", fonts::proportional_digits()),
        ("graded", fonts::graded()),
    ]
}

/// A scene node with `bounds` (x, y, width, height) and the fields of `look`.
pub fn node(id: &str, parent: Option<&str>, kind: &str, bounds: [f64; 4], look: Value) -> Value {
    let [x, y, width, height] = bounds;
    let mut node = json!({
        "id": id, "parentId": parent, "kind": kind,
        "bounds": {"x": x, "y": y, "width": width, "height": height},
        "lines": [], "fontId": null, "fontSize": 16, "lineHeight": 24, "assetId": null,
        "fit": "contain", "opacity": 1, "clip": false, "radius": 0, "crop": null,
        "fill": "transparent"
    });
    let look = look.as_object().unwrap().clone();
    node.as_object_mut().unwrap().extend(look);
    node
}

/// How far two pictures are apart, over all channels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Apart {
    /// The largest difference of a channel, of 255.
    pub most: u8,
    /// Pixels with a channel that differs by more than 8, the limit of the parity rule.
    pub beyond: usize,
    /// Of all pixels, per mille.
    pub share: f64,
}

impl Pixels {
    /// The same size, for pixels that are changed.
    pub fn copy(&self) -> Self {
        Self {
            width: self.width,
            height: self.height,
            rgba: self.rgba.clone(),
        }
    }

    pub fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        self.rgba[i..i + 4].try_into().unwrap()
    }

    pub fn apart(&self, other: &Self) -> Apart {
        assert_eq!((self.width, self.height), (other.width, other.height));
        let (a, b) = (self.rgba.as_chunks::<4>().0, other.rgba.as_chunks::<4>().0);
        let of = |(a, b): (&[u8; 4], &[u8; 4])| {
            let channels = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b));
            channels.max().unwrap_or_default()
        };
        let pixels = a.iter().zip(b).map(of);
        let (mut most, mut beyond) = (0, 0);
        for apart in pixels {
            most = most.max(apart);
            beyond += usize::from(apart > 8);
        }
        Apart {
            most,
            beyond,
            share: beyond as f64 * 1000.0 / a.len() as f64,
        }
    }

    /// Writes a PNG into `$FAGENT_PICTURES`, when that is set, to look at.
    pub fn save(&self, name: &str) {
        let Some(directory) = std::env::var_os("FAGENT_PICTURES") else {
            return;
        };
        let path = std::path::Path::new(&directory).join(format!("{name}.png"));
        let file = std::fs::File::create(path).unwrap();
        let mut png = png::Encoder::new(file, self.width, self.height);
        png.set_color(png::ColorType::Rgba);
        let straight = self.rgba.as_chunks::<4>().0.iter().flat_map(|p| {
            let of = |v: u8| (u32::from(v) * 255 / u32::from(p[3]).max(1)).min(255) as u8;
            [of(p[0]), of(p[1]), of(p[2]), p[3]]
        });
        let mut writer = png.write_header().unwrap();
        writer
            .write_image_data(&straight.collect::<Vec<_>>())
            .unwrap();
    }
}

pub fn cpu(picture: &impl Picture, (width, height): (u16, u16)) -> Pixels {
    let images = picture.images().into_iter();
    let images = images.map(|(w, h, rgba)| pixmap_source(rgba, w, h).unwrap());
    let mut context = vello_cpu::RenderContext::new(width, height);
    picture.draw(&mut context, images.collect());
    context.flush();
    let mut pixmap = vello_cpu::Pixmap::new(width, height);
    context.render(&mut pixmap, &mut vello_cpu::Resources::new());
    Pixels {
        width: width.into(),
        height: height.into(),
        rgba: pixmap.take_rgba8(ImageAlphaType::AlphaPremultiplied),
    }
}

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

fn device() -> Result<Gpu, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL | wgpu::Backends::VULKAN | wgpu::Backends::DX12,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = instance.request_adapter(&wgpu::RequestAdapterOptions::default());
    let adapter = pollster::block_on(adapter).map_err(|e| e.to_string())?;
    let device = adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
        ..Default::default()
    });
    let (device, queue) = pollster::block_on(device).map_err(|e| e.to_string())?;
    Ok(Gpu { device, queue })
}

/// `None` without a GPU.
pub fn gpu(picture: &impl Picture, (width, height): (u16, u16)) -> Option<Pixels> {
    static GPU: OnceLock<Option<Gpu>> = OnceLock::new();
    let gpu = GPU.get_or_init(|| {
        let gpu = device();
        if std::env::var_os("FAGENT_REQUIRE_GPU").is_some() {
            return Some(gpu.expect("FAGENT_REQUIRE_GPU is set"));
        }
        gpu.inspect_err(|e| eprintln!("compared with nothing, no GPU: {e}"))
            .ok()
    });
    let Gpu { device, queue } = gpu.as_ref()?;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = |width: u32, height: u32, usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let mut bindings = vello_gpu::TextureBindings::new();
    let images = picture.images().into_iter().enumerate();
    let images = images.map(|(i, (width, height, rgba))| {
        use wgpu::TextureUsages as Usage;
        let image = texture(width, height, Usage::TEXTURE_BINDING | Usage::COPY_DST);
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: None,
        };
        queue.write_texture(image.as_image_copy(), &rgba, layout, image.size());
        let id = TextureId(i as u64 + 1);
        bindings.insert(id, image.create_view(&Default::default()));
        Image {
            source: ImageSource::external_texture(id, TextureRegion::Full, true),
            width,
            height,
        }
    });
    let images = images.collect();
    let mut scene = vello_gpu::Scene::new(width, height);
    picture.draw(&mut scene, images);
    let config = vello_gpu::RenderTargetConfig {
        format,
        width,
        height,
    };
    let (mut renderer, mut resources) = vello_gpu::Renderer::new(device, queue, &config);
    let target = texture(
        width.into(),
        height.into(),
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    let mut encoder = device.create_command_encoder(&Default::default());
    renderer
        .render(
            &scene,
            &mut resources,
            &mut encoder,
            vello_gpu::RenderTarget {
                view: &target.create_view(&Default::default()),
                depth_view: None,
            },
            &bindings,
            vello_gpu::RenderOptions::default(),
        )
        .unwrap();
    Some(Pixels {
        width: width.into(),
        height: height.into(),
        rgba: read(device, queue, encoder, &target),
    })
}

fn read(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mut encoder: wgpu::CommandEncoder,
    texture: &wgpu::Texture,
) -> Vec<u8> {
    let row = texture.width() * 4;
    let stride = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(stride * texture.height()),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: None,
            },
        },
        texture.size(),
    );
    queue.submit([encoder.finish()]);
    let whole = buffer.slice(..);
    whole.map_async(wgpu::MapMode::Read, |mapped| mapped.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let bytes = whole.get_mapped_range().unwrap();
    let rows = bytes.chunks_exact(stride as usize);
    rows.flat_map(|line| &line[..row as usize])
        .copied()
        .collect()
}

/// `picture` as `vello_cpu` draws it. The GPU has to draw the same: no more than `share` per
/// mille of the pixels may be more than 8 of 255 off.
pub fn both(name: &str, picture: &impl Picture, size: (u16, u16), share: f64) -> Pixels {
    let cpu = cpu(picture, size);
    cpu.save(&format!("{name}-cpu"));
    if let Some(gpu) = gpu(picture, size) {
        gpu.save(&format!("{name}-gpu"));
        let apart = cpu.apart(&gpu);
        println!("{name}: {apart:?}");
        assert!(apart.share <= share, "{name}: {apart:?}");
    }
    cpu
}
