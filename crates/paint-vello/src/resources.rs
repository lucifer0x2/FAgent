//! Fonts and images the encoder can draw, plus caches that persist across
//! encodes: shaped lines and glyph outlines (shaping is the costly part of text).
use crate::contour;
use crate::outlines::{Outline, Outlines};
use crate::painter::Glyph;
use crate::shaped::{BentKey, Run, Shaped};
use crate::text_path::Bent;
use crate::typeface::{Faces, Setting, Shape as Drawn};
use fagent_layout::SceneNode;
use fagent_text::{DrawMemory, LineExtents, PathSink, ScalerFont};
#[cfg(feature = "cpu")]
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use vello_common::geometry::RectU16;
use vello_common::kurbo::{Affine, BezPath, Rect, Shape};
use vello_common::paint::{ImageSource, TextureRegion};
use vello_common::peniko::{Blob, FontData};

pub struct Image {
    pub source: ImageSource,
    /// Its size. Pixels of another size are stretched to it ([`Image::stretched`]).
    pub width: u32,
    pub height: u32,
}

impl Image {
    /// The same pixels, stretched to an image of `width` × `height`: one that was averaged down
    /// ([`crate::shrunk`]) is drawn like the larger one, and has tiles as large as that.
    pub fn stretched(mut self, width: u32, height: u32) -> Self {
        let own = (self.width, self.height);
        if let ImageSource::ExternalTexture { source_region, .. } = &mut self.source {
            // Only here is it known how large the texture is.
            let sides = (u16::try_from(own.0), u16::try_from(own.1));
            if let (true, (Ok(w), Ok(h))) = (own != (width, height), sides) {
                *source_region = TextureRegion::Rect(RectU16::new(0, 0, w, h));
            }
        }
        (self.width, self.height) = (width, height);
        self
    }

    /// From the pixels of `source` to those of the image.
    pub(crate) fn stretch(&self) -> Affine {
        let (width, height) = match &self.source {
            ImageSource::Pixmap(pixmap) => (pixmap.width(), pixmap.height()),
            ImageSource::ExternalTexture {
                source_region: TextureRegion::Rect(own),
                ..
            } => (own.width(), own.height()),
            _ => return Affine::IDENTITY,
        };
        let by = |size: u32, own: u16| f64::from(size) / f64::from(own.max(1));
        Affine::scale_non_uniform(by(self.width, width), by(self.height, height))
    }
}

/// An image as the encoder finds it.
pub(crate) struct Stored {
    pub image: Image,
    /// Each about half as large as the one before. Pictures ([`crate::made`]) have so few pixels
    /// that most of an image's would be skipped, and what is left of a fine pattern is not its mean.
    smaller: Vec<Image>,
    /// Pixels of the picture for one px of the scene.
    scale: f64,
}

impl Stored {
    fn new(image: Image) -> Self {
        Self {
            image,
            smaller: Vec::new(),
            scale: 1.0,
        }
    }

    /// What to draw where `at` puts the pixels of the image, and where to put that.
    pub fn source(&self, at: Affine) -> (&ImageSource, Affine) {
        let of = |image: &'_ Image| at * image.stretch();
        let mut found = (&self.image.source, of(&self.image));
        for image in &self.smaller {
            if found.1.determinant().abs().sqrt() * self.scale >= FINE {
                break;
            }
            found = (&image.source, of(image));
        }
        found
    }
}

/// How large a pixel of an image has to be in a picture, in pixels of that, to be seen.
const FINE: f64 = 0.7;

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
    /// By [`fagent_layout::image_key`]: one that is adjusted is an image of its own.
    pub(crate) images: BTreeMap<String, Stored>,
    /// Pixels of those images that are in pictures ([`crate::made`]), which the CPU draws.
    copies: BTreeMap<String, Stored>,
}

/// What another thread needs to make pictures ([`crate::Prepared::make_wanted`]): the fonts, and the pixels of the
/// images that are in some. Both are shared with the [`Resources`] they are of.
#[cfg(feature = "cpu")]
pub struct Sources {
    fonts: Vec<(String, fagent_text::Font, FontData)>,
    copies: Vec<(String, Image)>,
}

#[cfg(feature = "cpu")]
impl Resources {
    pub fn sources(&self) -> Sources {
        let fonts = self.fonts.iter();
        let copies = self.copies.iter().map(|(id, stored)| {
            let (width, height) = (stored.image.width, stored.image.height);
            let source = stored.image.source.clone();
            let image = Image {
                source,
                width,
                height,
            };
            (id.clone(), image)
        });
        Sources {
            fonts: fonts
                .map(|(id, font)| (id.clone(), font.faces.plain().clone(), font.data.clone()))
                .collect(),
            copies: copies.collect(),
        }
    }

    /// Has the fonts and images of `sources` and no others from now on. What it found out about those it had
    /// already is kept.
    pub fn adopt(&mut self, sources: &Sources) {
        let mut fonts = std::mem::take(&mut self.fonts);
        for (id, font, data) in &sources.fonts {
            let known = fonts.remove(id);
            let same = known.filter(|known| known.data.data.id() == data.data.id());
            let font = same.unwrap_or_else(|| Font::new(font.clone(), data.clone()));
            self.fonts.insert(id.clone(), font);
        }
        let mut copies = std::mem::take(&mut self.copies);
        for (id, image) in &sources.copies {
            let pixels = |image: &Image| match &image.source {
                ImageSource::Pixmap(pixels) => Some(Arc::as_ptr(pixels)),
                _ => None,
            };
            let size = |image: &Image| (image.width, image.height);
            let known = copies.remove(id);
            let same = known.filter(|known| {
                (pixels(&known.image), size(&known.image)) == (pixels(image), size(image))
            });
            let copy = same.unwrap_or_else(|| {
                let (width, height) = size(image);
                let source = image.source.clone();
                Stored::new(Image {
                    source,
                    width,
                    height,
                })
            });
            self.copies.insert(id.clone(), copy);
        }
    }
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
        let data = FontData::new(Blob::from(font.sfnt_bytes().to_vec()), 0);
        self.fonts.insert(id.into(), Font::new(font, data));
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
        let id = id.into();
        // One of another content under the same name.
        self.copies.remove(&id);
        if let ImageSource::Pixmap(_) = &image.source {
            let (width, height) = (image.width, image.height);
            let source = image.source.clone();
            let copy = Image {
                source,
                width,
                height,
            };
            self.copies.insert(id.clone(), Stored::new(copy));
        }
        self.images.insert(id, Stored::new(image));
    }

    /// The pixels of an image that a backend keeps elsewhere, for the pictures it is in
    /// ([`crate::Prepared::copied_images`]).
    pub fn add_copy(&mut self, id: impl Into<String>, copy: Image) {
        self.copies.insert(id.into(), Stored::new(copy));
    }

    pub fn has_copy(&self, id: &str) -> bool {
        self.copies.contains_key(id)
    }

    /// Runs `draw` with the images that the CPU can draw.
    #[cfg(feature = "cpu")]
    pub(crate) fn on_cpu<R>(&mut self, draw: impl FnOnce(&mut Self) -> R) -> R {
        std::mem::swap(&mut self.images, &mut self.copies);
        let drawn = draw(self);
        std::mem::swap(&mut self.images, &mut self.copies);
        drawn
    }

    /// Gets `images` ready to be drawn small. Within [`Resources::on_cpu`].
    #[cfg(feature = "cpu")]
    pub(crate) fn halve(&mut self, images: &[Cow<'_, str>]) {
        for id in images {
            if let Some(stored) = self.images.get_mut(&**id) {
                if stored.smaller.is_empty() {
                    stored.smaller = crate::made::halves(&stored.image);
                }
            }
        }
    }

    /// The next picture has `scale` pixels for one px of the scene.
    #[cfg(feature = "cpu")]
    pub(crate) fn picture_begins(&mut self, scale: f64) {
        for stored in self.images.values_mut() {
            stored.scale = scale;
        }
    }

    /// Forgets one image that its backend no longer has, or is to free.
    pub fn remove_image(&mut self, id: &str) -> Option<Image> {
        self.copies.remove(id);
        self.images.remove(id).map(|stored| stored.image)
    }

    /// Forgets every image, when the backend that holds them is gone.
    pub fn clear_images(&mut self) {
        self.images.clear();
        self.copies.clear();
    }

    pub fn has_font(&self, id: &str) -> bool {
        self.fonts.contains_key(id)
    }

    /// Width and height of an image that is there.
    pub fn image_size(&self, id: &str) -> Option<(u32, u32)> {
        let image = &self.images.get(id)?.image;
        Some((image.width, image.height))
    }

    pub fn has_image(&self, id: &str) -> bool {
        self.images.contains_key(id)
    }
}

impl Font {
    fn new(font: fagent_text::Font, data: FontData) -> Self {
        Self {
            data,
            faces: Faces::new(font),
            shaped: Shaped::default(),
            sizes: HashMap::new(),
        }
    }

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

    /// The middle of each glyph of the line `text`, CSS px along it: that of a letter for the marks on it,
    /// with the space after it, as browsers have it.
    pub(crate) fn middles(&mut self, text: &str, set: Setting) -> Option<Vec<f64>> {
        let font = self.faces.font(set);
        let run = font.positioned_run(text, set.size(), set.spacing()).ok()?;
        let (mut pen, mut middles) = (0.0, Vec::with_capacity(run.glyphs.len()));
        for letter in run.glyphs.chunk_by(|a, b| a.cluster == b.cluster) {
            let wide: f64 = letter.iter().map(|glyph| glyph.x_advance).sum();
            middles.extend(letter.iter().map(|_| pen + wide / 2.0));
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

    /// What lines `width` CSS px wide along the outlines of `run` cover, see [`crate::contour`].
    pub(crate) fn stroked(&mut self, run: &Run, set: Setting, width: f32) -> Option<Arc<Outlines>> {
        let scale = self.size(set)?.scale;
        let em = f64::from(set.size()) / scale;
        Some(run.stroked(width.to_bits(), || {
            let outline = |g: &Glyph| {
                let outline = self.outline(g.id, set)?;
                let draw = || {
                    let line = contour::stroked(&outline, f64::from(width) / scale, em);
                    Some(Arc::new(line))
                };
                let key = (g.id, set.shape(), width.to_bits());
                Some(Outline {
                    path: self.shaped.path(key, draw)?,
                    x: g.x,
                    y: g.y,
                })
            };
            Outlines::new(run.glyphs.iter().filter_map(outline).collect())
        }))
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
        self.shaped.path((glyph, set.shape(), 0), draw)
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
