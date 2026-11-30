//! Viewer-only text level of detail (Task 53 phase 1 prototypes). [`TextLod::OFF`] is
//! today's drawing exactly: text below the greeking threshold as one bar per line, the
//! rest as one filled outline per glyph, decided at the exact device scale. The
//! prototypes, all behind the viewer's debug flag and never reached by export:
//!
//! - [`Small::WordBars`] (D): below the threshold, one bar per word from the shaping run;
//! - [`Large::BandGlyphs`] (A1): glyph outlines pre-scaled to the zoom band's ppem and
//!   flattened once, cached per (glyph, size, band) and drawn scaled by device/band;
//! - [`Large::LinePaths`] (A2): every glyph of a shaped line merged into one cached path,
//!   exact curves, drawn as one fill;
//! - `decision_scale` (C): the greeking decision at the zoom band's scale, so it changes
//!   only at band edges;
//! - [`Large::SnappedOutlines`] (native proxy of B, the GPU atlas with the device ppem
//!   snapped to a step, [`snap_ppem`]): each outline scaled about its glyph origin so the
//!   run's device ppem lands on the step; glyph positions stay exact.
use crate::color;
use crate::painter::Painter;
use crate::resources::Font;
use crate::text::{self, decoration};
use crate::text_cache::{TextCache, TextKey};
use crate::EncodeOptions;
use fagent_layout::SceneNode;
use vello_common::kurbo::{self, Affine, PathEl, Rect};
use vello_common::peniko::Color;

/// Representation below the greeking threshold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Small {
    /// One bar per line over the x-height band (today).
    #[default]
    Bars,
    /// One bar per word.
    WordBars,
}

/// Representation at or above the greeking threshold.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Large {
    /// One filled outline per glyph (today; the backend glyph pipeline when it has one).
    #[default]
    Outlines,
    /// Cached outlines flattened at `band_scale` (≤ the device scale), drawn scaled up.
    /// Painters with a glyph pipeline ([`Painter::has_glyph_pipeline`]) draw
    /// [`Large::Outlines`] instead.
    BandGlyphs { band_scale: f64 },
    /// One cached path per shaped line; [`Large::Outlines`] with a glyph pipeline.
    LinePaths,
    /// Outlines with the device ppem snapped to `ppem_step` octaves ([`snap_ppem`]); the
    /// backend glyph pipeline, when it has one, snaps by its own setting.
    SnappedOutlines { ppem_step: f64 },
}

/// How text is drawn ([`crate::EncodeOptions::text`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextLod {
    pub small: Small,
    pub large: Large,
    /// Device scale the greeking decision uses; 0 or less uses the exact device scale.
    pub decision_scale: f64,
}

impl TextLod {
    /// Today's drawing; export uses it explicitly.
    pub const OFF: Self = Self {
        small: Small::Bars,
        large: Large::Outlines,
        decision_scale: 0.0,
    };
}

impl Default for TextLod {
    fn default() -> Self {
        Self::OFF
    }
}

/// The zoom band of device scale `scale`: `floor(2·log2 scale)`, so band `b` covers
/// `[2^(b/2), 2^((b+1)/2))` (the bands of the viewer's node level of detail).
pub fn band_index(scale: f64) -> i32 {
    (2.0 * scale.log2()).floor() as i32
}

/// The lower edge of `scale`'s zoom band, `2^(band_index/2)` (≤ `scale`).
pub fn band_scale(scale: f64) -> f64 {
    2f64.powf(f64::from(band_index(scale)) / 2.0)
}

/// `ppem` snapped to a step of `step` octaves: `2^(round(log2(ppem) / step) · step)`, so
/// the result is within `step / 2` octave of `ppem` and constant inside a step. `ppem`
/// itself when `step` is 0 (off), either input is not a positive finite number or the
/// snapped value would not be one (a subnormal step).
pub fn snap_ppem(ppem: f64, step: f64) -> f64 {
    if !(step > 0.0 && step.is_finite() && ppem > 0.0 && ppem.is_finite()) {
        return ppem;
    }
    let q = ((ppem.log2() / step).round() * step).exp2();
    if q > 0.0 && q.is_finite() {
        q
    } else {
        ppem
    }
}

/// The factor `q / ppem` by which glyph shapes scale when the device ppem of a run,
/// `font_size × sqrt(|det|)` of `transform`'s linear part, snaps to `step` octaves
/// ([`snap_ppem`]); exactly 1 when off or degenerate.
pub fn ppem_snap_factor(font_size: f64, transform: Affine, step: f64) -> f64 {
    let ppem = font_size * transform.determinant().abs().sqrt();
    let q = snap_ppem(ppem, step);
    if q == ppem || !(ppem > 0.0 && ppem.is_finite()) {
        1.0
    } else {
        q / ppem
    }
}

/// Flattening tolerance of band glyphs, band px (≤ 0.1·√2 device px after scaling up).
pub const BAND_FLATTEN_TOLERANCE: f64 = 0.1;

/// A text node whose font is bound, as `options` asks: bars or word bars when the font
/// size at the decision scale is under `greek_below_px`, else outlines, band glyphs or
/// line paths. With [`TextLod::OFF`] exactly the encoder's original text branch.
/// Returns (glyphs drawn, lines drawn as bars).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    fill: Option<Color>,
    font: &mut Font,
    cache: &mut TextCache,
    alpha: f32,
    camera: Affine,
    device_scale: f64,
    options: &EncodeOptions,
) -> (usize, usize) {
    let lod = options.text;
    let decide = if lod.decision_scale > 0.0 {
        lod.decision_scale
    } else {
        device_scale
    };
    if f64::from(n.font_size) * decide < options.greek_below_px {
        let lines = match lod.small {
            Small::Bars => text::greek(p, n, fill, alpha),
            Small::WordBars => words(p, n, fill, font, alpha),
        };
        return (0, lines);
    }
    let glyphs = match lod.large {
        // A1/A2 replace per-glyph outline paths; a backend glyph pipeline (the GPU
        // "glyph-run"/"atlas" text modes) draws no outline paths, so with one they fall
        // back to the normal path (`fill_glyphs` first) instead of switching it off.
        Large::BandGlyphs { .. } | Large::LinePaths if p.has_glyph_pipeline() => {
            text::paint(p, n, fill, font, alpha, camera, 0.0)
        }
        Large::Outlines => text::paint(p, n, fill, font, alpha, camera, 0.0),
        Large::SnappedOutlines { ppem_step } => {
            text::paint(p, n, fill, font, alpha, camera, ppem_step)
        }
        Large::BandGlyphs { band_scale } => {
            band_glyphs(p, n, fill, font, cache, alpha, camera, band_scale)
        }
        Large::LinePaths => line_paths(p, n, fill, font, cache, alpha, camera),
    };
    (glyphs, 0)
}

/// D: one bar per word at the greek bar's alpha and band. Returns the lines drawn; a
/// line that does not shape falls back to its whole-line bar.
pub(crate) fn words<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    fill: Option<Color>,
    font: &mut Font,
    alpha: f32,
) -> usize {
    let Some(c) = color::solid_color(fill, alpha * 0.4) else {
        return 0;
    };
    p.set_paint(c.into());
    let (bx, by, size) = (
        f64::from(n.bounds.x),
        f64::from(n.bounds.y),
        f64::from(n.font_size),
    );
    for l in &n.lines {
        let (x, baseline) = (bx + f64::from(l.x), by + f64::from(l.y));
        let (top, bottom) = (baseline - 0.55 * size, baseline);
        match font.words(&l.text, n.font_size, n.letter_spacing) {
            Some(words) => {
                for &[x0, x1] in words.iter() {
                    let (x0, x1) = (x + f64::from(x0), x + f64::from(x1));
                    p.fill_rect(&Rect::new(x0, top, x1, bottom));
                }
            }
            None => p.fill_rect(&Rect::new(x, top, x + f64::from(l.width), bottom)),
        }
    }
    n.lines.len()
}

/// A1: glyph outlines flattened at the band's ppem, cached, drawn with
/// `camera × translate(glyph) × scale(1 / band_scale)`. Returns the glyphs drawn.
#[allow(clippy::too_many_arguments)]
pub(crate) fn band_glyphs<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    fill: Option<Color>,
    font: &mut Font,
    cache: &mut TextCache,
    alpha: f32,
    camera: Affine,
    band_scale: f64,
) -> usize {
    let Some(c) = color::solid_color(fill, alpha) else {
        return 0;
    };
    let Some(units) = font.scale(n.font_size) else {
        return 0;
    };
    if !(band_scale > 0.0 && band_scale.is_finite()) {
        return 0;
    }
    p.set_paint(c.into());
    // Keyed by the exact scale the outline is flattened at.
    let band = band_scale.to_bits();
    let to_band = Affine::scale_non_uniform(units * band_scale, -units * band_scale);
    let from_band = Affine::scale(1.0 / band_scale);
    let (bx, by) = (f64::from(n.bounds.x), f64::from(n.bounds.y));
    let (serial, size) = (font.serial, n.font_size.to_bits());
    let mut drawn = 0;
    for l in &n.lines {
        let (lx, ly) = (bx + f64::from(l.x), by + f64::from(l.y));
        if let Some(run) = font.run(&l.text, n.font_size, n.letter_spacing) {
            for g in run.iter() {
                let key = TextKey::Glyph {
                    font: serial,
                    glyph: g.id,
                    size,
                    band_scale: band,
                };
                let path = cache.get_or_insert_with(key, || {
                    let outline = font.outline(g.id, n.font_size)?;
                    let mut out = Vec::new();
                    let scaled = outline.iter().map(|el| to_band * el);
                    kurbo::flatten(scaled, BAND_FLATTEN_TOLERANCE, |el| out.push(el));
                    Some((out, 1))
                });
                let Some((path, _)) = path else {
                    continue;
                };
                p.set_transform(
                    camera
                        * Affine::translate((lx + f64::from(g.x), ly + f64::from(g.y)))
                        * from_band,
                );
                p.fill_path(&path);
                drawn += 1;
            }
        }
        decoration(p, n, lx, ly, f64::from(l.width), camera);
    }
    p.set_transform(camera);
    drawn
}

/// A2: every glyph of a shaped line as one cached path (line-local CSS px, exact
/// curves), one fill per line. Returns the glyphs of the runs drawn.
pub(crate) fn line_paths<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    fill: Option<Color>,
    font: &mut Font,
    cache: &mut TextCache,
    alpha: f32,
    camera: Affine,
) -> usize {
    let Some(c) = color::solid_color(fill, alpha) else {
        return 0;
    };
    let Some(units) = font.scale(n.font_size) else {
        return 0;
    };
    p.set_paint(c.into());
    let (bx, by) = (f64::from(n.bounds.x), f64::from(n.bounds.y));
    let mut drawn = 0;
    for l in &n.lines {
        let (lx, ly) = (bx + f64::from(l.x), by + f64::from(l.y));
        if let Some((id, run)) = font.run_with_id(&l.text, n.font_size, n.letter_spacing) {
            let key = TextKey::Line {
                font: font.serial,
                run: id,
            };
            let path = cache.get_or_insert_with(key, || {
                let (mut out, mut glyphs): (Vec<PathEl>, u32) = (Vec::new(), 0);
                for g in run.iter() {
                    let Some(outline) = font.outline(g.id, n.font_size) else {
                        continue;
                    };
                    let at = Affine::translate((f64::from(g.x), f64::from(g.y)))
                        * Affine::scale_non_uniform(units, -units);
                    out.extend(outline.iter().map(|el| at * el));
                    glyphs += 1;
                }
                (!out.is_empty()).then_some((out, glyphs))
            });
            if let Some((path, glyphs)) = path {
                p.set_transform(camera * Affine::translate((lx, ly)));
                p.fill_path(&path);
                // Glyphs with an outline, as the other paths count them.
                drawn += glyphs as usize;
            }
        }
        decoration(p, n, lx, ly, f64::from(l.width), camera);
    }
    p.set_transform(camera);
    drawn
}
