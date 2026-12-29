//! Fonts and images the encoder can draw, plus caches that persist across
//! encodes: shaped lines and glyph outlines (shaping is the costly part of text).
use crate::outlines::{Outline, Outlines};
use crate::painter::Glyph;
use crate::shaped::{BentKey, Run, Shaped};
use crate::text_path::Bent;
use crate::typeface::{Faces, Setting, Shape as Drawn};
use fagent_layout::SceneNode;
use fagent_text::{DrawMemory, LineExtents, PathSink, ScalerFont};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use vello_common::kurbo::{BezPath, Rect, Shape};
use vello_common::paint::ImageSource;
use vello_common::peniko::{Blob, FontData};

pub struct Image {
    pub source: ImageSource,
    pub width: u32,
    pub height: u32,
}

/// When shaped lines and outlines that were not drawn lately are forgotten: about 500,000 glyphs.
/// There can be twice as much, and as much as one picture has.
const SHAPED_BYTES: usize = 16 << 20;

pub(crate) struct Font {
    faces: Faces,
    shaped: Shaped,
    /// Decoded SFNT for backend glyph pipelines, and instances.
    pub(crate) data: FontData,
    sizes: HashMap<Drawn, Option<Size>>,
}

/// What a font size decides.
#[derive(Clone)]
pub(crate) struct Size {
    /// Normalized variation coordinates (weight, optical size, axes of the text).
    pub(crate) coords: Arc<[i16]>,
    /// Font units per CSS px.
    pub(crate) scale: f64,
    pub(crate) line: LineExtents,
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
                faces: Faces::new(font),
                shaped: Shaped::default(),
                sizes: HashMap::new(),
            },
        );
    }

    /// A picture begins. Lines and glyphs that no picture had for long are forgotten here, and
    /// nowhere else: what one picture has is there for the next one.
    pub fn start_picture(&mut self) {
        self.forget_beyond(SHAPED_BYTES);
    }

    pub(crate) fn forget_beyond(&mut self, bytes: usize) {
        for font in self.fonts.values_mut() {
            font.faces.start_picture();
        }
        let recent = self.fonts.values().map(|font| font.shaped.recent_bytes());
        if recent.sum::<usize>() > bytes {
            for font in self.fonts.values_mut() {
                font.shaped.age();
                // Sizes come with lines, and one that is still drawn is quickly made again.
                font.sizes.clear();
            }
        }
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
    #[cfg(test)]
    pub(crate) fn shaped_bytes(&self) -> usize {
        self.shaped.bytes()
    }

    #[cfg(test)]
    pub(crate) fn sizes(&self) -> usize {
        self.sizes.len()
    }

    /// How text node `n` is set in this font.
    pub(crate) fn setting(&mut self, n: &SceneNode) -> Setting {
        self.faces.setting(n)
    }

    pub(crate) fn run(&mut self, text: &str, set: Setting) -> Option<Arc<Run>> {
        let font = self.faces.font(set);
        let shape = || {
            let run = font.positioned_run(text, set.size(), set.spacing()).ok()?;
            let glyphs = run.glyphs.iter().map(|g| Glyph {
                id: g.id.to_u32(),
                x: g.x as f32,
                y: g.y as f32,
            });
            Some(Run::new(glyphs.collect()))
        };
        self.shaped.run(text, set, shape)
    }

    pub(crate) fn known_bent(&mut self, key: &BentKey) -> Option<Bent> {
        self.shaped.bent(key)
    }

    pub(crate) fn keep_bent(&mut self, key: BentKey, bent: Bent) {
        self.shaped.keep_bent(key, bent);
    }

    /// The middle of each glyph of the line `text`, CSS px along it: that of a letter for the marks on it.
    pub(crate) fn middles(&mut self, text: &str, set: Setting) -> Option<Vec<f64>> {
        let font = self.faces.font(set);
        let run = font.positioned_run(text, set.size(), set.spacing()).ok()?;
        let (mut pen, mut middles) = (0.0, Vec::with_capacity(run.glyphs.len()));
        for letter in run.glyphs.chunk_by(|a, b| a.cluster == b.cluster) {
            let wide: f64 = letter.iter().map(|glyph| glyph.x_advance).sum();
            // Without the space after it.
            let own = wide - f64::from(set.spacing());
            middles.extend(letter.iter().map(|_| pen + own / 2.0));
            pen += wide;
        }
        Some(middles)
    }

    /// The outlines of `run`, which was shaped as `set`. Glyphs without ink have none.
    pub(crate) fn outlines<'a>(&mut self, run: &'a Run, set: Setting) -> &'a Arc<Outlines> {
        run.outlines.get_or_init(|| {
            let outline = |g: &Glyph| {
                Some(Outline {
                    path: self.outline(g.id, set)?,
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
    pub(crate) fn ink(&mut self, text: &str, set: Setting) -> Option<Rect> {
        let run = self.run(text, set)?;
        if let Some(ink) = run.ink.get() {
            return *ink;
        }
        let scale = self.size(set)?.scale;
        let boxes = self.outlines(&run, set).iter().map(|outline| {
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
    pub(crate) fn size(&mut self, set: Setting) -> Option<Size> {
        let (font, size) = (self.faces.font(set), set.size());
        let instance = || {
            let instance = font.shaping_font_at_size(size).ok()?;
            Some(Size {
                coords: instance
                    .normalized_coords()
                    .iter()
                    .map(|c| c.to_bits())
                    .collect(),
                scale: f64::from(size) / f64::from(instance.units_per_em()),
                line: font.line_extents(size).ok()?,
            })
        };
        self.sizes
            .entry(set.shape())
            .or_insert_with(instance)
            .clone()
    }

    /// Export strictness: the font must instance at `size`, the line
    /// must position, and every glyph with ink must have an outline. Warms the run cache.
    #[cfg(feature = "export")]
    pub(crate) fn check_line(
        &mut self,
        text: &str,
        set: Setting,
    ) -> Result<(), (&'static str, &'static str)> {
        let font = self.faces.font(set);
        let instance = font
            .shaping_font_at_size(set.size())
            .map_err(|_| ("TEXT_SHAPING_FAILED", "Could not instance scene font"))?;
        let run = self
            .run(text, set)
            .ok_or(("TEXT_SHAPING_FAILED", "Could not position scene line"))?;
        for g in &run.glyphs {
            let ink = instance
                .glyph_metrics()
                .extents(fagent_text::GlyphId::new(g.id))
                .is_some_and(|e| e.width != 0.0 && e.height != 0.0);
            if ink && self.outline(g.id, set).is_none() {
                return Err((
                    "UNSUPPORTED_FEATURE",
                    "Non-outline glyph rasterization is not supported",
                ));
            }
        }
        Ok(())
    }

    /// The outline of a glyph in font units, y up.
    pub(crate) fn outline(&mut self, glyph: u32, set: Setting) -> Option<Arc<BezPath>> {
        let font = self.faces.font(set);
        let draw = || {
            let instance = font.shaping_font_at_size(set.size()).ok()?;
            let scaler = ScalerFont::unhinted(instance, None);
            let outline = scaler.outline(fagent_text::GlyphId::new(glyph))?;
            let mut sink = Sink(BezPath::new());
            outline.draw(DrawMemory::Scratch, &mut sink).ok()?;
            (!sink.0.elements().is_empty()).then(|| Arc::new(sink.0))
        };
        self.shaped.path((glyph, set.shape()), draw)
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
