//! Row bands of an export above 16 Mpx (Task 57): which rows each band keeps and which it draws.
//!
//! Plain fills, strokes, text, images, clips and opacity groups are per-pixel, so a band only
//! needs its own rows. A blurred shadow is a `vello_cpu` filter layer whose pixmap is sized
//! from the shape's own bounding box clipped to the target and blurred through a decimation
//! pyramid; clipped by a band edge, its pyramid is aligned differently and the blur drifts by
//! a few levels. So a band grows until every blurred shadow reaching its kept rows lies inside
//! it whole (exactly as in one pass), up to [`Bands::span`]; past that it falls back to an
//! overlap of the widest blur's visible reach.
use crate::turns;
use crate::vector::Vectors;
use crate::{direct, geometry};
use fagent_layout::{SceneNode, Shadow};
use fagent_paint_core::{PaintScene, RenderError};
use vello_common::kurbo::Rect;

/// vello_cpu's tile height: band rows, overlaps and band tops are multiples of it.
pub(super) const STRIP: u32 = 4;

/// When and how [`super::render_png`] draws in bands.
#[derive(Clone, Copy)]
pub(super) struct Bands {
    /// Largest target drawn in one pass and encoded with `encode_png` (today's bytes).
    pub single_pass: u64,
    /// Device pixels one band holds with its fallback overlaps (see [`band_rows`]).
    pub pixels: u64,
    /// Device pixels a band may grow to so that its blurred shadows are drawn whole.
    pub span: u64,
    /// Most pixels all bands may draw, overlaps included, as a multiple of the target's.
    pub redraw: u64,
}
pub(super) const BANDS: Bands = Bands {
    single_pass: 16_000_000,
    pixels: 4_194_304,
    span: 16_000_000,
    redraw: 4,
};

const BLUR_TOO_WIDE: &str = "A shadow blur this wide cannot be exported in bands at this width and scale; use a smaller scale or blur";

/// The bands of one `width`×`height` target.
pub(super) struct Plan {
    width: u32,
    height: u32,
    rows: u32,
    pad: u32,
    span: u64,
    /// Device rows `[top, bottom)` each blurred shadow's filter layer may touch.
    filters: Vec<(f64, f64)>,
}

impl Plan {
    /// Fails with `PIXEL_BUDGET` when even a band of one strip plus both fallback overlaps
    /// would pass [`Bands::span`] at this width, or when the bands would draw more than
    /// [`Bands::redraw`] times the target's pixels (overlaps redrawn around thin bands): a
    /// wide target with a large blur. The plan is checked before anything is drawn.
    pub fn new(
        scene: &PaintScene,
        scale: f64,
        (width, height): (u32, u32),
        bands: Bands,
    ) -> Result<Self, RenderError> {
        let pad = shadow_pad(scene, scale);
        let too_wide = || RenderError::new("PIXEL_BUDGET", BLUR_TOO_WIDE);
        let rows = band_rows(width, bands, pad).ok_or_else(too_wide)?;
        let plan = Self {
            width,
            height,
            rows,
            pad,
            span: bands.span,
            filters: filter_rows(scene, scale),
        };
        let target = u64::from(width) * u64::from(height);
        if plan.drawn() > target.saturating_mul(bands.redraw) {
            return Err(too_wide());
        }
        Ok(plan)
    }

    /// Device pixels all bands draw, overlaps included.
    pub fn drawn(&self) -> u64 {
        (0..self.height)
            .step_by(self.rows as usize)
            .map(|y| {
                let (top, bottom, _) = self.band(y);
                u64::from(bottom - top) * u64::from(self.width)
            })
            .sum()
    }

    /// For the band whose kept rows start at `y`: the rows `[top, bottom)` it draws and how
    /// many it keeps. `top` is a multiple of [`STRIP`] and `bottom - top` fits a u16 target.
    pub fn band(&self, y: u32) -> (u32, u32, u32) {
        let end = (y + self.rows).min(self.height);
        let (mut top, mut bottom) = (f64::from(y), f64::from(end));
        for &(t, b) in &self.filters {
            if t < f64::from(end) && b > f64::from(y) {
                top = top.min(t);
                bottom = bottom.max(b);
            }
        }
        let top = top.max(0.0).floor() as u32 / STRIP * STRIP;
        let bottom = (bottom.ceil() as u32).min(self.height);
        let rows = bottom - top;
        if rows <= u32::from(u16::MAX) && u64::from(rows) * u64::from(self.width) <= self.span {
            return (top, bottom, end - y);
        }
        let bottom = (end + self.pad).min(self.height);
        (y.saturating_sub(self.pad), bottom, end - y)
    }
}

/// Fallback overlap: rows to the farthest visible Gaussian reach (3 sigma = 1.5 × blur, as
/// viewport culling assumes) of any shadow at `scale`, plus a strip, in whole strips.
pub(super) fn shadow_pad(scene: &PaintScene, scale: f64) -> u32 {
    let blur = blurred(scene, None)
        .map(|(_, _, s)| s.blur)
        .fold(0.0_f32, f32::max);
    ((1.5 * f64::from(blur) * scale).ceil() as u32 + STRIP).next_multiple_of(STRIP)
}

/// Rows each band keeps: what `bands.pixels` holds at `width` after both fallback overlaps, in
/// whole strips. When the overlap leaves too little, a band keeps up to `2 × pad` rows so
/// redrawn rows stay at most half of it, but a whole band (`rows + 2 × pad`) never passes
/// `bands.span` nor vello_cpu's u16 targets. `None` when not even one strip fits.
pub(super) fn band_rows(width: u32, bands: Bands, pad: u32) -> Option<u32> {
    let per = |pixels: u64| (pixels / u64::from(width.max(1))).min(u64::from(u16::MAX)) as u32;
    let most = per(bands.span.max(bands.pixels));
    if most < 2 * pad + STRIP {
        return None;
    }
    let rows = per(bands.pixels)
        .saturating_sub(2 * pad)
        .max(2 * pad)
        .min(most - 2 * pad);
    Some((rows / STRIP * STRIP).max(STRIP))
}

/// Device rows a node's blurred shadows can draw into, over-estimated: the shape moved by
/// its offset and spread, an inset ring grown by 3 sigma + 1, the filter's own 3 sigma
/// padding and tile rounding (the same reach as `shadow.rs` and vello's `blur_radius`), wherever the node is
/// painted.
fn filter_rows(scene: &PaintScene, scale: f64) -> Vec<(f64, f64)> {
    let grow = 2.0 * f64::from(STRIP);
    let casts = |n: &SceneNode| n.vector.is_some() && !n.cast_shadows().is_empty();
    let vectors = match scene.nodes.iter().any(casts) {
        true => Vectors::new(&scene.nodes, Default::default()),
        false => Vectors::default(),
    };
    let ways = turns::ways(&scene.nodes);
    blurred(scene, Some(&vectors))
        .flat_map(|(i, of, s)| {
            let offset = s.x.abs().max(s.y.abs()) + s.spread.abs();
            let reach = f64::from(offset) + 3.0 * f64::from(s.blur) + 1.0;
            let all = of.inflate(reach, reach);
            let rows = move |r: Rect| (r.y0 * scale - grow, r.y1 * scale + grow);
            let ways = ways.get(i).map(Vec::as_slice).unwrap_or_default();
            let upright = ways.is_empty().then(|| rows(all));
            let turned = ways
                .iter()
                .map(move |way| rows(way.transform_rect_bbox(all)));
            // Few of them, so a list for each does no harm.
            upright.into_iter().chain(turned).collect::<Vec<_>>()
        })
        .collect()
}

/// Shadows drawn with a blur filter, as `shadow.rs` draws them: never on a hidden node (whose
/// `hidden` covers hidden ancestors too) nor when the shadow's source rectangle is empty (an
/// outer one grown by its spread, an inner one shrunk by it, over-estimated from the bounds). With
/// what casts them: the box, where the glyphs of a text are, or the ink of a vector, which is
/// somewhere without `vectors`; before them the place of the node in the scene.
fn blurred<'a>(
    scene: &'a PaintScene,
    vectors: Option<&'a Vectors>,
) -> impl Iterator<Item = (usize, Rect, &'a Shadow)> {
    let shown = || scene.nodes.iter().enumerate().filter(|(_, n)| !n.hidden);
    let boxes = shown()
        .flat_map(|(i, n)| n.shadow.iter().map(move |s| (i, n, s)))
        .filter(|(_, n, s)| {
            let spread = if s.inset { -s.spread } else { s.spread };
            n.bounds.width + 2.0 * spread > 0.0 && n.bounds.height + 2.0 * spread > 0.0
        })
        .map(|(i, n, s)| (i, geometry::rect(&n.bounds), s));
    let cast = shown().flat_map(move |(i, n)| {
        let ink = match (&n.vector, vectors) {
            (None, _) => Some(direct::room(n)),
            (Some(_), None) => Some(Rect::ZERO),
            (Some(_), Some(vectors)) => vectors.ink(i),
        };
        let shadows = n.cast_shadows().iter();
        shadows.filter_map(move |s| Some((i, ink?, s)))
    });
    boxes.chain(cast).filter(|(_, _, s)| s.blur > 0.0)
}
