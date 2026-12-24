//! Fonts and images the encoder can draw, plus caches that persist across
//! encodes: shaped lines and glyph outlines (shaping is the costly part of text).
use fagent_text::{DrawMemory, PathSink, ScalerFont};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};
use vello_common::kurbo::{BezPath, Rect, Shape};
use vello_common::paint::ImageSource;
use vello_common::peniko::{Blob, FontData};

pub struct Image {
    pub source: ImageSource,
    pub width: u32,
    pub height: u32,
}

use crate::outlines::{Outline, Outlines};
pub(crate) use crate::painter::Glyph;

pub(crate) struct Font {
    font: fagent_text::Font,
    /// Font-unit outlines (y up) by (glyph, size bits): optical size varies outlines.
    outlines: HashMap<(u32, u32), Option<Arc<BezPath>>>,
    /// Shaped lines by (size bits, spacing bits), then by their text.
    runs: HashMap<(u32, u32), HashMap<String, Arc<Run>>>,
    /// Decoded SFNT for backend glyph pipelines, and instances by size bits.
    pub(crate) data: FontData,
    sizes: HashMap<u32, Option<Size>>,
}

/// One shaped line.
pub(crate) struct Run {
    pub(crate) glyphs: Box<[Glyph]>,
    /// See [`Font::outlines`].
    outlines: OnceLock<Arc<Outlines>>,
    /// See [`Font::ink`].
    ink: OnceLock<Option<Rect>>,
}

/// What a font size decides.
#[derive(Clone)]
pub(crate) struct Size {
    /// Normalized variation coordinates (optical size).
    pub(crate) coords: Arc<[i16]>,
    /// Font units per CSS px.
    pub(crate) scale: f64,
}

#[derive(Default)]
pub struct Resources {
    pub(crate) fonts: BTreeMap<String, Font>,
    pub(crate) images: BTreeMap<String, Image>,
}

impl Resources {
    pub fn new() -> Self {
        Self::default()
    }

    /// Verifies the bytes against the manifest hash and binds the manifest face.
    pub fn add_font(&mut self, manifest: &fagent_layout::Font, bytes: &[u8]) -> Result<(), String> {
        let font = fagent_text::Font::from_bytes(bytes, &manifest.hash)
            .and_then(|f| f.with_face(&manifest.family, manifest.weight, &manifest.style))
            .map_err(|e| format!("font {}: {e}", manifest.id))?;
        self.insert_font(manifest.id.clone(), font);
        Ok(())
    }

    /// Binds an already verified face (e.g. from `fagent-paint-core` preparation).
    pub fn insert_font(&mut self, id: impl Into<String>, font: fagent_text::Font) {
        self.fonts.insert(
            id.into(),
            Font {
                data: FontData::new(Blob::from(font.sfnt_bytes().to_vec()), 0),
                font,
                outlines: HashMap::new(),
                runs: HashMap::new(),
                sizes: HashMap::new(),
            },
        );
    }

    pub fn add_image(&mut self, id: impl Into<String>, image: Image) {
        self.images.insert(id.into(), image);
    }

    /// Forgets every image, when the backend that holds them is gone.
    pub fn clear_images(&mut self) {
        self.images.clear();
    }

    pub fn has_font(&self, id: &str) -> bool {
        self.fonts.contains_key(id)
    }

    pub fn has_image(&self, id: &str) -> bool {
        self.images.contains_key(id)
    }
}

impl Font {
    pub(crate) fn run(&mut self, text: &str, size: f32, spacing: f32) -> Option<Arc<Run>> {
        let runs = self
            .runs
            .entry((size.to_bits(), spacing.to_bits()))
            .or_default();
        if let Some(run) = runs.get(text) {
            return Some(run.clone());
        }
        let run = self.font.positioned_run(text, size, spacing).ok()?;
        let run = Arc::new(Run {
            glyphs: run
                .glyphs
                .iter()
                .map(|g| Glyph {
                    id: g.id.to_u32(),
                    x: g.x as f32,
                    y: g.y as f32,
                })
                .collect(),
            outlines: OnceLock::new(),
            ink: OnceLock::new(),
        });
        runs.insert(text.to_owned(), run.clone());
        Some(run)
    }

    /// The outlines of `run`, which was shaped at `size`. Glyphs without ink have none.
    pub(crate) fn outlines<'a>(&mut self, run: &'a Run, size: f32) -> &'a Arc<Outlines> {
        run.outlines.get_or_init(|| {
            let outline = |g: &Glyph| {
                Some(Outline {
                    path: self.outline(g.id, size)?,
                    x: g.x,
                    y: g.y,
                })
            };
            Arc::new(Outlines::new(
                run.glyphs.iter().filter_map(outline).collect(),
            ))
        })
    }

    /// The box of a line's glyph outlines in CSS px from its origin; `None` without any.
    pub(crate) fn ink(&mut self, text: &str, size: f32, spacing: f32) -> Option<Rect> {
        let run = self.run(text, size, spacing)?;
        if let Some(ink) = run.ink.get() {
            return *ink;
        }
        let scale = self.size(size)?.scale;
        let boxes = self.outlines(&run, size).iter().map(|outline| {
            let b = outline.path.bounding_box();
            let (x, y) = (f64::from(outline.x), f64::from(outline.y));
            // Font units are y-up.
            let (y0, y1) = (y - b.y1 * scale, y - b.y0 * scale);
            Rect::new(x + b.x0 * scale, y0, x + b.x1 * scale, y1)
        });
        let ink = boxes.reduce(|a, b| a.union(b));
        *run.ink.get_or_init(|| ink)
    }

    /// `None` when the size is invalid.
    pub(crate) fn size(&mut self, size: f32) -> Option<Size> {
        let font = &self.font;
        let instance = || {
            let instance = font.shaping_font_at_size(size).ok()?;
            Some(Size {
                coords: instance
                    .normalized_coords()
                    .iter()
                    .map(|c| c.to_bits())
                    .collect(),
                scale: f64::from(size) / f64::from(instance.units_per_em()),
            })
        };
        self.sizes
            .entry(size.to_bits())
            .or_insert_with(instance)
            .clone()
    }

    /// Export strictness: the font must instance at `size`, the line
    /// must position, and every glyph with ink must have an outline. Warms the run cache.
    #[cfg(feature = "export")]
    pub(crate) fn check_line(
        &mut self,
        text: &str,
        size: f32,
        spacing: f32,
    ) -> Result<(), (&'static str, &'static str)> {
        let instance = self
            .font
            .shaping_font_at_size(size)
            .map_err(|_| ("TEXT_SHAPING_FAILED", "Could not instance scene font"))?;
        let run = self
            .run(text, size, spacing)
            .ok_or(("TEXT_SHAPING_FAILED", "Could not position scene line"))?;
        for g in &run.glyphs {
            let ink = instance
                .glyph_metrics()
                .extents(fagent_text::GlyphId::new(g.id))
                .is_some_and(|e| e.width != 0.0 && e.height != 0.0);
            if ink && self.outline(g.id, size).is_none() {
                return Err((
                    "UNSUPPORTED_FEATURE",
                    "Non-outline glyph rasterization is not supported",
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn outline(&mut self, glyph: u32, size: f32) -> Option<Arc<BezPath>> {
        let key = (glyph, size.to_bits());
        if let Some(path) = self.outlines.get(&key) {
            return path.clone();
        }
        let instance = self.font.shaping_font_at_size(size).ok()?;
        let scaler = ScalerFont::unhinted(instance, None);
        let path = scaler
            .outline(fagent_text::GlyphId::new(glyph))
            .and_then(|o| {
                let mut sink = Sink(BezPath::new());
                o.draw(DrawMemory::Scratch, &mut sink).ok()?;
                (!sink.0.elements().is_empty()).then(|| Arc::new(sink.0))
            });
        self.outlines.insert(key, path.clone());
        path
    }
}

struct Sink(BezPath);
impl PathSink for Sink {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((f64::from(x), f64::from(y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((f64::from(x), f64::from(y)));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0
            .quad_to((f64::from(a), f64::from(b)), (f64::from(x), f64::from(y)));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.curve_to(
            (f64::from(a), f64::from(b)),
            (f64::from(c), f64::from(d)),
            (f64::from(x), f64::from(y)),
        );
    }
    fn close(&mut self) {
        self.0.close_path();
    }
}

/// A CPU image source from premultiplied RGBA8.
#[cfg(feature = "cpu")]
pub fn pixmap_source(rgba: Vec<u8>, width: u32, height: u32) -> Result<Image, String> {
    use vello_common::peniko::ImageAlphaType;
    use vello_common::pixmap::{PixelMetadata, Pixmap};
    let (w, h) = (
        u16::try_from(width).map_err(|_| "image too wide")?,
        u16::try_from(height).map_err(|_| "image too tall")?,
    );
    let pixmap = Pixmap::from_parts(
        rgba,
        w,
        h,
        PixelMetadata::new(ImageAlphaType::AlphaPremultiplied, true),
    );
    Ok(Image {
        source: ImageSource::Pixmap(Arc::new(pixmap)),
        width,
        height,
    })
}
