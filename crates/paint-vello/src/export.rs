//! Strict native PNG export with `vello_cpu`. The scene contract (validation, hash-checked
//! fonts, shared image decode with EXIF + ICC→sRGB, readiness, `MISSING_GLYPH`) comes from
//! `fagent-paint-core` (the contract the removed tiny-skia painter also used); drawing is the viewer's encoder
//! with export options fixed: glyph outlines, Gaussian filter shadows, no greeking, no culling,
//! and above scale 1 baselines on the device pixels where a browser puts them.
//!
//! [`render_png`] (Task 57) paints a target above 16 Mpx in full-width row bands, each
//! culled to the rows it draws (its own, grown to hold its blurred shadows whole; see
//! `export_bands.rs`), and streams the kept rows into one PNG; memory stays near one band.
use crate::adjust::{adjust, image_keys};
use crate::encode::{encode_nodes, EncodeOptions, Prepared};
use crate::{copy_side, pixmap_source, shrunk, CpuShelf, Resources, Shadows};
use fagent_paint_core::{
    encode_png, encode_png_bands, validate, DecodedImage, DrawStats, PaintScene, Raster,
    RenderError, RenderOptions, ResourceReadiness, Resources as Bytes, SceneIndex,
    PNG_BYTES_EXCEEDED,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use vello_common::kurbo::{Affine, Rect};
use vello_common::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext, RenderSettings};

#[path = "export_bands.rs"]
mod bands;
use bands::{Bands, Plan, BANDS};
#[path = "export_pictures.rs"]
mod pictures;
/// Of the noise that a texture is moved by, for SVG's `feTurbulence`.
pub use crate::made::{frequency, OCTAVES};
pub use pictures::{picture, pictures, Embedded, Pictures};

/// Provenance `engineVersion` of PNGs from [`render`].
pub const ENGINE_VERSION: &str = concat!(
    "fagent-paint-vello-",
    env!("CARGO_PKG_VERSION"),
    "/vello_cpu-0.4.0"
);

/// Fixed for export: never the viewer's level-of-detail shortcuts.
const OPTIONS: EncodeOptions = EncodeOptions {
    shadows: Shadows::Filter,
    viewport: None,
    greek_below_px: 0.0,
    collapse_below_px: 0.0,
    lod_scale: 0.0,
    stand_in: crate::StandIn::Coverage,
    elide_clips: false,
    direct: false,
    widest_blur: 0.0,
    whole_labels: false,
    device_baselines: true,
    #[cfg(test)]
    direct_shadows: false,
};

/// A strict export already encoded as PNG: [`Raster`] without the pixels.
#[derive(Clone, Debug)]
pub struct EncodedPng {
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
    /// For a banded target `opacity_layers` is the most any one band pushed.
    pub draw: DrawStats,
    pub diagnostics: Vec<Value>,
    pub readiness: Vec<ResourceReadiness>,
}

/// Renders an already-computed scene with `vello_cpu`: the `fagent-paint-core` validation,
/// error codes, readiness and diagnostics, then the viewer's encoder.
/// Cancellation is checked between preparation, each text line, encoding and rasterization;
/// one rasterization pass is not interruptible.
pub fn render(
    scene: &PaintScene,
    resources: &Bytes<'_>,
    options: &RenderOptions<'_>,
) -> Result<Raster, RenderError> {
    let size = validate(scene, resources, options)?;
    render_validated(scene, resources, options, size)
}

/// [`render`] then the PNG, at most `max_bytes` long. A target of at most 16 Mpx with both
/// sides ≤ 65,535 is one pass and exactly `encode_png(render())`; a larger one (up to
/// `options.max_pixels`, width ≤ 65,535) is drawn in bands and streamed ([`encode_png_bands`]).
/// Cancellation is also checked before every band.
pub fn render_png(
    scene: &PaintScene,
    resources: &Bytes<'_>,
    options: &RenderOptions<'_>,
    max_bytes: usize,
) -> Result<EncodedPng, RenderError> {
    render_png_with(scene, resources, options, max_bytes, BANDS)
}

fn render_png_with(
    scene: &PaintScene,
    resources: &Bytes<'_>,
    options: &RenderOptions<'_>,
    max_bytes: usize,
    bands: Bands,
) -> Result<EncodedPng, RenderError> {
    let (width, height) = validate(scene, resources, options)?;
    if u64::from(width) * u64::from(height) <= bands.single_pass && target(width, height).is_ok() {
        let raster = render_validated(scene, resources, options, (width, height))?;
        let png = encode_png(&raster)?;
        if png.len() > max_bytes {
            return Err(RenderError::new("PIXEL_BUDGET", PNG_BYTES_EXCEEDED));
        }
        return Ok(EncodedPng {
            width,
            height,
            png,
            draw: raster.draw,
            diagnostics: raster.diagnostics,
            readiness: raster.readiness,
        });
    }
    let w = u16::try_from(width).map_err(|_| RenderError::budget())?;
    options.check()?;
    let plan = Plan::new(scene, options.scale, (width, height), bands)?;
    let mut setup = Setup::new(scene, resources, options, false)?;
    let stride = width as usize * 4;
    let mut layers = 0;
    let png = encode_png_bands(width, height, max_bytes, |y| {
        options.check()?;
        // Rows drawn around the kept ones (for blurred shadows) are dropped after drawing.
        let (top, bottom, keep) = plan.band(y);
        let rows = bottom - top;
        let camera = Affine::translate((0.0, -f64::from(top))) * Affine::scale(options.scale);
        let view = Rect::new(0.0, 0.0, f64::from(width), f64::from(rows));
        let (mut rgba, pushed) = setup.draw((w, rows as u16), camera, Some(view), options)?;
        layers = layers.max(pushed);
        let keep = keep as usize;
        rgba.drain(..(y - top) as usize * stride);
        rgba.truncate(keep * stride);
        Ok(rgba)
    })?;
    Ok(EncodedPng {
        width,
        height,
        png,
        draw: setup.stats(layers),
        diagnostics: setup.diagnostics,
        readiness: setup.readiness,
    })
}

fn render_validated(
    scene: &PaintScene,
    resources: &Bytes<'_>,
    options: &RenderOptions<'_>,
    (width, height): (u32, u32),
) -> Result<Raster, RenderError> {
    let size = target(width, height)?;
    options.check()?;
    let mut setup = Setup::new(scene, resources, options, false)?;
    let (rgba, layers) = setup.draw(size, Affine::scale(options.scale), None, options)?;
    Ok(Raster {
        width,
        height,
        rgba,
        draw: setup.stats(layers),
        source_scene_key: scene.provenance.source_scene_key.clone(),
        diagnostics: setup.diagnostics,
        readiness: setup.readiness,
    })
}

/// vello_cpu targets are u16-sized; the shared budget allows a 16M-pixel strip.
fn target(width: u32, height: u32) -> Result<(u16, u16), RenderError> {
    match (u16::try_from(width), u16::try_from(height)) {
        (Ok(w), Ok(h)) => Ok((w, h)),
        _ => Err(RenderError::budget()),
    }
}

/// Everything one export draws from: validated resources and the encoder's caches.
struct Setup<'s> {
    nodes: &'s [fagent_layout::SceneNode],
    prepared: Prepared,
    paint: Resources,
    diagnostics: Vec<Value>,
    readiness: Vec<ResourceReadiness>,
}

impl<'s> Setup<'s> {
    /// `whole_tiles`: the pictures of patterns are for boxes of any size, not just those in `scene`.
    fn new(
        scene: &'s PaintScene,
        resources: &Bytes<'_>,
        options: &RenderOptions<'_>,
        whole_tiles: bool,
    ) -> Result<Self, RenderError> {
        let prepared = resources.prepare(scene, options)?;
        SceneIndex::new(&scene.nodes)?;
        let mut paint = Resources::new();
        add_images(
            &mut paint,
            &image_keys(&scene.nodes),
            prepared.images,
            options,
        )?;
        for font in &scene.fonts {
            if let Some(face) = prepared.fonts.get(&font.id) {
                paint.insert_font(font.id.clone(), face.clone());
            }
        }
        check_text(scene, &mut paint, options)?;
        let mut pictures = Prepared::from_nodes(&scene.nodes);
        pictures.effects.whole_tiles = whole_tiles;
        make_pictures(&pictures, scene, &mut paint, options)?;
        Ok(Self {
            nodes: &scene.nodes,
            prepared: pictures,
            paint,
            diagnostics: prepared.diagnostics,
            readiness: prepared.readiness,
        })
    }

    /// Premultiplied RGBA8 of a `size` target seen through `camera`, and the opacity layers
    /// pushed. `viewport` (target px) culls subtrees that cannot touch it.
    fn draw(
        &mut self,
        (w, h): (u16, u16),
        camera: Affine,
        viewport: Option<Rect>,
        options: &RenderOptions<'_>,
    ) -> Result<(Vec<u8>, usize), RenderError> {
        let mut ctx = RenderContext::new_with(w, h, RenderSettings::default());
        let encode = EncodeOptions {
            viewport,
            ..OPTIONS
        };
        let stats = encode_nodes(
            &mut ctx,
            self.nodes,
            &self.prepared,
            &mut self.paint,
            camera,
            encode,
        );
        options.check()?;
        ctx.flush();
        let mut pixmap = Pixmap::new(w, h);
        ctx.render(&mut pixmap, &mut vello_cpu::Resources::new());
        options.check()?;
        let rgba = pixmap.take_rgba8(ImageAlphaType::AlphaPremultiplied);
        Ok((rgba, stats.opacity_layers))
    }

    fn stats(&self, opacity_layers: usize) -> DrawStats {
        DrawStats {
            drawn_lines: self.nodes.iter().map(|n| n.lines.len()).sum(),
            opacity_layers,
            opacity_layer_fallbacks: 0,
        }
    }
}

/// Puts `images` into `paint` in every way of `keys` that they are shown in. The copies that takes are coarser
/// where they would be more than fit ([`copy_side`]).
fn add_images(
    paint: &mut Resources,
    keys: &BTreeMap<String, BTreeSet<String>>,
    images: BTreeMap<String, DecodedImage>,
    options: &RenderOptions<'_>,
) -> Result<(), RenderError> {
    let ways = |id: &String| keys.get(id).map_or(0, BTreeSet::len);
    let assets = images
        .iter()
        .map(|(id, image)| ((image.width, image.height), ways(id)));
    let assets: Vec<_> = assets.collect();
    for (id, image) in images {
        let size = (image.width, image.height);
        let mut add = |key: &String, mut rgba: Vec<u8>, own: (u32, u32)| {
            options.check()?;
            adjust(key, &mut rgba);
            let image = pixmap_source(rgba, own.0, own.1).map_err(|_| {
                RenderError::new("RESOURCE_LIMIT", "Image exceeds the vello_cpu size limit")
            })?;
            paint.add_image(key, image.stretched(size.0, size.1));
            Ok(())
        };
        let mut keys = keys.get(&id).map(BTreeSet::iter).unwrap_or_default();
        let Some(first) = keys.next() else {
            continue;
        };
        if keys.len() > 0 {
            let most = copy_side(size, assets.iter().copied());
            let small = shrunk(&image.rgba, size.0, size.1, most);
            let (rgba, own) = match &small {
                Some((rgba, width, height)) => (rgba, (*width, *height)),
                None => (&image.rgba, size),
            };
            for key in keys {
                add(key, rgba.clone(), own)?;
            }
        }
        add(first, image.rgba, size)?;
    }
    Ok(())
}

/// Makes every picture that an effect needs, or the export fails. They are the same for every band.
fn make_pictures(
    prepared: &Prepared,
    scene: &PaintScene,
    paint: &mut Resources,
    options: &RenderOptions<'_>,
) -> Result<(), RenderError> {
    let mut stopped = Ok(());
    let mut more = || {
        stopped = options.check();
        stopped.is_ok()
    };
    let making = prepared.make(&scene.nodes, paint, &mut CpuShelf, None, &mut more);
    stopped?;
    match making.failed {
        None => Ok(()),
        Some(error) => Err(RenderError::new("RESOURCE_LIMIT", &error)),
    }
}

/// Every drawable text line shapes and outlines, or the export fails (`TEXT_SHAPING_FAILED` / `UNSUPPORTED_FEATURE`).
fn check_text(
    scene: &PaintScene,
    paint: &mut Resources,
    options: &RenderOptions<'_>,
) -> Result<(), RenderError> {
    for n in scene.nodes.iter().filter(|n| n.kind == "text") {
        let Some(font) = n.font_id.as_ref().and_then(|id| paint.fonts.get_mut(id)) else {
            continue; // a placeholder (non-strict) or already a readiness failure
        };
        let set = font.setting(n);
        for line in &n.lines {
            options.check()?;
            font.check_line(&line.text, set)
                .map_err(|(code, message)| RenderError::new(code, message))?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "export_band_tests.rs"]
mod band_tests;

#[cfg(test)]
#[path = "export_baseline_tests.rs"]
mod baseline_tests;
