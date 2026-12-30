//! Node level of detail (Task 52): per subtree a camera-independent stand-in, one rect
//! and one color, that the encoder draws instead of the subtree when its on-screen size
//! is below [`crate::EncodeOptions::collapse_below_px`]. Built once in
//! [`crate::Prepared`]; the policy (zoom bands, ramp, gate) lives in the engine.
//!
//! The rect is the union of the node's own bounds and its visible descendants' rects
//! (no shadow, stroke or text growth, but all that a vector paints, and where a text along a path
//! is), each clipped by
//! clipping ancestors; a zero-area box uses its stroke's outer rect, and one that may
//! still paint without any rect is never collapsed, nor are its ancestors below the
//! nearest clipping one. Rects and their longest sides are kept as contiguous `f32`
//! arrays: the collapse test reads one `f32` per visited node before any other cache.
//!
//! The color is a coverage-weighted (area, premultiplied) average over that rect, built
//! in paint order like the encoder draws: the own fill (a gradient as the mean of its
//! stops), text as its greek bars ([`crate::text::greek`]), an image as
//! a neutral gray, a vector as its colors over the area each one covers, then the children's stand-ins composited source-over as one layer
//! ([`children`]: side by side they add up by area, as child groups do, and a child over
//! a full-size one composites over it), then the stroke ring by its area; the node
//! opacity is applied last.
//! Hidden nodes and nodes with opacity ≤ 0 add nothing. Shadows are left out.
use crate::color;
use crate::geometry;
use crate::painter::Painter;
use crate::prepared::{Cached, Prepared};
use crate::vector::Vector;
use crate::{cull, decoration, stroke, text};
use fagent_layout::{SceneNode, TextLine};
use vello_common::kurbo::{BezPath, Rect, Shape};
use vello_common::peniko::Color;

/// Which color a stand-in is drawn with (the own-fill variant is for comparisons).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StandIn {
    /// Coverage-weighted average of the whole subtree (the viewer's choice).
    #[default]
    Coverage,
    /// The node's own fill only (nothing for a group without one).
    OwnFill,
}

/// Stand-ins of every node of one [`Prepared`], indexed like its node list.
#[derive(Clone, Debug, Default)]
pub(crate) struct StandIns {
    /// Scene-px `[x0, y0, x1, y1]`; all zero for a subtree that paints nothing.
    rects: Vec<[f32; 4]>,
    /// Longest side of `rects[i]` in scene px.
    longest: Vec<f32>,
    /// The coverage color, node opacity applied, as premultiplied RGBA8 (4 bytes per
    /// node instead of 16). Each stored channel is within half an 8-bit step; drawn over
    /// a background the color and alpha errors add, so the output can be off by about
    /// one step.
    colors: Vec<[u8; 4]>,
    /// Clipping nodes whose clip cannot cut anything ([`cull::inside_clip`]).
    clip_free: Vec<bool>,
}

impl StandIns {
    /// Longest side of node `i`'s stand-in in scene px.
    #[inline]
    pub fn longest(&self, i: usize) -> f32 {
        self.longest[i]
    }

    /// Node `i`'s stand-in rect `[x0, y0, x1, y1]` in scene px (all zero: none).
    #[inline]
    pub fn rect(&self, i: usize) -> [f32; 4] {
        self.rects[i]
    }

    /// Node `i`'s coverage color (straight alpha).
    pub fn color(&self, i: usize) -> Color {
        unpremultiply(self.premul(i))
    }

    /// Node `i`'s coverage color, premultiplied.
    pub fn premul(&self, i: usize) -> Premul {
        self.colors[i].map(|v| f32::from(v) / 255.0)
    }

    /// Whether node `i` clips but every visible child stays inside its clip shape, so
    /// the clip layer can be skipped (gated by the caller: not byte-identical).
    #[inline]
    pub fn clip_free(&self, i: usize) -> bool {
        self.clip_free[i]
    }

    /// Draws node `i`'s stand-in with `color` at the inherited `alpha`: one
    /// `fill_rect`, no layer. The current transform must be the camera.
    pub fn draw<P: Painter>(&self, p: &mut P, i: usize, color: Color, alpha: f32) {
        fill_stand_in(p, self.rects[i], color, alpha);
    }

    pub fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        self.rects.capacity() * size_of::<[f32; 4]>()
            + self.longest.capacity() * size_of::<f32>()
            + self.colors.capacity() * size_of::<[u8; 4]>()
            + self.clip_free.capacity() * size_of::<bool>()
    }
}

/// A stand-in `rect` filled with `color` at the inherited `alpha`: one `fill_rect`, no
/// layer; nothing for an empty rect. The current transform must be the camera.
pub(crate) fn fill_stand_in<P: Painter>(p: &mut P, rect: [f32; 4], color: Color, alpha: f32) {
    let [x0, y0, x1, y1] = rect.map(f64::from);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    if let Some(c) = color::solid_color(Some(color), alpha) {
        p.set_paint(c.into());
        p.fill_rect(&Rect::new(x0, y0, x1, y1));
    }
}

/// Premultiplied RGBA.
pub(crate) type Premul = [f32; 4];

/// Source-over of `src`, spread over `share` of the rect, onto `dst`.
pub(crate) fn over(dst: Premul, src: Premul, share: f64) -> Premul {
    let f = share.clamp(0.0, 1.0) as f32;
    let a = src[3] * f;
    std::array::from_fn(|k| src[k] * f + dst[k] * (1.0 - a))
}

pub(crate) fn premul(c: Color) -> Premul {
    c.premultiply().components
}

/// Unnormalised coverage of side-by-side parts: Σ area × premultiplied color, px².
pub(crate) type Coverage = [f64; 4];

/// Adds a part of `area` px² painted with `color` to `sum`.
pub(crate) fn add(sum: &mut Coverage, area: f64, color: Premul) {
    for k in 0..4 {
        sum[k] += area * f64::from(color[k]);
    }
}

/// `sum` spread over `total` px²: exact for parts that do not overlap. Overlapping
/// parts count twice, so an alpha above 1 is clamped and the color channels are scaled
/// with it (the area-weighted mean color, opaque).
pub(crate) fn average(sum: Coverage, total: f64) -> Premul {
    if total <= 0.0 {
        return [0.0; 4];
    }
    let scale = (1.0 / total).min(1.0 / sum[3].max(f64::MIN_POSITIVE));
    sum.map(|v| (v * scale) as f32)
}

fn area(r: Rect) -> f64 {
    r.width().max(0.0) * r.height().max(0.0)
}

fn non_empty(r: Rect) -> Option<Rect> {
    (r.width() > 0.0 && r.height() > 0.0).then_some(r)
}

/// Whether the encoder can paint `n` at all: hidden nodes and nodes with opacity ≤ 0
/// return before anything is drawn, so they add nothing to a stand-in.
pub(crate) fn paints(n: &SceneNode) -> bool {
    !n.hidden && (n.opacity > 0.0 || n.opacity.is_nan())
}

/// Stand-ins for `nodes`, the list `prepared` (whose tree and colors are complete) was
/// built from.
pub(crate) fn build(nodes: &[SceneNode], prepared: &Prepared) -> StandIns {
    let mut rects: Vec<Option<Rect>> = vec![None; nodes.len()];
    let mut colors: Vec<Premul> = vec![[0.0; 4]; nodes.len()];
    let mut clip_free = vec![false; nodes.len()];
    let mut never = vec![false; nodes.len()];
    let paint_extents = cull::clip_extents(nodes, prepared);
    // Iterative post-order: parents are finished after all of their children.
    let mut stack: Vec<(usize, bool)> = prepared.roots.iter().map(|&i| (i, false)).collect();
    let mut seen = vec![false; nodes.len()];
    while let Some((i, done)) = stack.pop() {
        if done {
            let n = &nodes[i];
            if !paints(n) {
                continue;
            }
            let kids = &prepared.children[i];
            let b = geometry::rect(&n.bounds);
            clip_free[i] = n.clip && cull::inside_clip(nodes, prepared, &paint_extents, i);
            let clipped = |c: usize| {
                let r = rects[c]?;
                let r = if n.clip { r.intersect(b) } else { r };
                non_empty(r)
            };
            // A zero-area box (a 1000 × 0 divider) still paints its centre or outside
            // strokes: its own rect is then the union of the strokes' outer rects.
            // Per stroke, its ring (built once and reused for the coverage below).
            let rings: Vec<_> = n.strokes().map(|s| stroke::edges(n, s)).collect();
            let outer = rings.iter().flatten().map(|e| e.outer);
            let mut r = non_empty(b).or_else(|| outer.reduce(|a, b| a.union(b)));
            // A path drawn for another view box may be many times as large as its node, and that of
            // a text may lead far out of it, as may the marker under one.
            let band = prepared.bands.get(i, n);
            let away = band.map(|band| band.bounding_box());
            let marker = decoration::bars(n).map(|(bar, _)| bar);
            for ink in prepared
                .vectors
                .ink(i)
                .into_iter()
                .chain(away)
                .chain(marker)
            {
                r = Some(r.map_or(ink, |r| r.union(ink)));
            }
            for &c in kids {
                if let Some(child) = clipped(c) {
                    r = Some(r.map_or(child, |r| r.union(child)));
                }
            }
            let Some(r) = r else {
                // No rect, yet it may paint (a shadow with spread, text lines outside a
                // zero-size box): never collapse it rather than let it vanish.
                let e = prepared.extents[i];
                if e.width() > 0.0 && e.height() > 0.0 {
                    never[i] = true;
                }
                continue;
            };
            // A never-collapsed descendant may paint outside this rect; unless this
            // node's clip bounds it, collapsing here would hide it all the same.
            if !n.clip && kids.iter().any(|&c| never[c]) {
                never[i] = true;
            }
            let total = area(r);
            let lookup = prepared.cached(i, n);
            let c = lookup.get();
            let mut p = own(n, c, band, b, r, total);
            if let Some(vector) = prepared.vectors.get(i) {
                for (color, covered) in vector.coverage() {
                    p = over(p, color, covered / total);
                }
            }
            let parts = kids
                .iter()
                .filter_map(|&k| clipped(k).map(|child| (area(child), colors[k])));
            p = over(p, children(parts, total), 1.0);
            let strokes = n.strokes().zip(c.strokes.as_chunks::<4>().0);
            for ((s, colors), e) in strokes.zip(&rings) {
                if let Some(e) = e {
                    let ring = area(e.outer.intersect(r)) - area(e.inner.intersect(r));
                    p = over(p, sides(&s.width, colors), ring / total);
                }
            }
            let opacity = n.opacity.clamp(0.0, 1.0);
            colors[i] = p.map(|v| v * opacity);
            rects[i] = Some(r);
        } else if !seen[i] {
            seen[i] = true;
            stack.push((i, true));
            stack.extend(prepared.children[i].iter().map(|&c| (c, false)));
        }
    }
    let rects: Vec<[f32; 4]> = rects
        .iter()
        .map(|r| r.map_or([0.0; 4], |r| [r.x0, r.y0, r.x1, r.y1].map(|v| v as f32)))
        .collect();
    let longest = rects
        .iter()
        .zip(&never)
        .map(|([x0, y0, x1, y1], &never)| {
            if never {
                f32::INFINITY
            } else {
                (x1 - x0).max(y1 - y0)
            }
        })
        .collect();
    StandIns {
        rects,
        longest,
        colors: colors.into_iter().map(pack).collect(),
        clip_free,
    }
}

/// The node's own paint before its children: box fill, then greek bars or the image
/// gray, over the stand-in rect `r` of area `total`.
fn own(
    n: &SceneNode,
    c: Cached<'_>,
    band: Option<&BezPath>,
    b: Rect,
    r: Rect,
    total: f64,
) -> Premul {
    let share = area(b) / total;
    let mut p = [0.0; 4];
    match n.kind.as_str() {
        "text" => {
            let bars: f64 = match n.text_path.is_some() {
                true => band.map_or(0.0, |band| band.area().abs()),
                false => {
                    let bar = |l: &TextLine| {
                        let (x, y) = text::baseline(n, l);
                        let top = y - text::bar_height(n);
                        area(Rect::new(x, top, x + f64::from(l.width), y).intersect(r))
                    };
                    n.lines.iter().map(bar).sum()
                }
            };
            let line = |mut p: Premul| {
                if let Some(ink) = decoration::own_color(n).or(c.fill) {
                    for (bar, share) in decoration::bars(n) {
                        let color = premul(ink.multiply_alpha(share));
                        p = over(p, color, area(bar.intersect(r)) / total);
                    }
                }
                p
            };
            let is_under = decoration::is_under(n);
            if is_under {
                p = line(p);
            }
            if let Some(ink) = c.fill {
                p = over(p, premul(ink.multiply_alpha(text::BAR)), bars / total);
            }
            if !is_under {
                p = line(p);
            }
        }
        "image" => p = over(p, premul(IMAGE_STAND_IN), share),
        _ => {
            if let Some(fill) = box_fill(c) {
                p = over(p, premul(fill), share);
            }
        }
    }
    p
}

/// The children's stand-ins `(area, color)` in paint order as one layer over a rect of
/// area `total`. Each child is taken to overlap the ones before it as little as the
/// areas allow, and to cover their mean color where it does: children side by side add
/// up (Σ area × color, as child groups do, [`crate::groups`]), a child over a
/// full-size one composites source-over, and the alpha never exceeds 1.
///
/// Known limit: overlap is estimated only as the excess of the summed areas over the
/// parent rect, so children stacked inside a smaller area are treated as side by side.
/// A 100×100 parent with two opaque 50×100 children at the same spot gets alpha 1.0 with
/// the two colors mixed instead of alpha 0.5 in the top child's color. The estimate is
/// exact for side-by-side (auto-layout) children. Child groups ([`crate::groups`]) add
/// every member and clamp once at the end, so when a full-size first child exists they
/// differ slightly from this sequential rule; both apply only below the collapse
/// threshold.
fn children(parts: impl Iterator<Item = (f64, Premul)>, total: f64) -> Premul {
    let mut p: Coverage = [0.0; 4];
    let mut covered = 0.0;
    for (a, c) in parts {
        let a = a.min(total);
        let overlap = (covered + a - total).max(0.0);
        let keep = if covered > 0.0 {
            1.0 - overlap / covered * f64::from(c[3])
        } else {
            1.0
        };
        for k in 0..4 {
            p[k] = p[k] * keep + f64::from(c[k]) * a / total;
        }
        covered = (covered + a).min(total);
    }
    p.map(|v| v as f32)
}

/// Width-weighted mean of the side colors.
fn sides(width: &[f32; 4], colors: &[Option<Color>]) -> Premul {
    let mut sum = [0.0f32; 4];
    let mut weight = 0.0f32;
    for (w, c) in width.iter().zip(colors) {
        let (Some(c), true) = (c, *w > 0.0) else {
            continue;
        };
        let p = premul(*c);
        for k in 0..4 {
            sum[k] += p[k] * w;
        }
        weight += w;
    }
    if weight > 0.0 {
        sum.map(|v| v / weight)
    } else {
        sum
    }
}

/// A gray for images until a per-asset average exists.
pub(crate) const IMAGE_STAND_IN: Color = Color::from_rgba8(0xc8, 0xcc, 0xd2, 0xff);

/// The solid fill, or the premultiplied mean of a gradient's stops.
fn box_fill(c: Cached<'_>) -> Option<Color> {
    if c.stops.is_empty() {
        c.fill
    } else {
        mean(c.stops)
    }
}

/// The [`StandIn::OwnFill`] color: the node's own box paint (the image gray for an
/// image, nothing for text) with its opacity applied.
pub(crate) fn own_fill(prepared: &Prepared, i: usize, n: &SceneNode) -> Color {
    let lookup = prepared.cached(i, n);
    let fill = match n.kind.as_str() {
        "text" => None,
        "image" => Some(IMAGE_STAND_IN),
        "vector" => prepared.vectors.get(i).and_then(Vector::top_color),
        _ => box_fill(lookup.get()),
    };
    fill.unwrap_or(Color::TRANSPARENT)
        .multiply_alpha(n.opacity.clamp(0.0, 1.0))
}

/// Premultiplied mean of `colors`; `None` when one does not parse (the painter then
/// drops the whole gradient too).
pub(crate) fn mean(colors: &[Option<Color>]) -> Option<Color> {
    let mut sum = [0.0f32; 4];
    for c in colors {
        let p = premul((*c)?);
        for k in 0..4 {
            sum[k] += p[k];
        }
    }
    let n = colors.len().max(1) as f32;
    Some(unpremultiply(sum.map(|v| v / n)))
}

/// Premultiplied components rounded to RGBA8, each color channel at most its alpha.
fn pack(p: Premul) -> [u8; 4] {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = q(p[3]);
    [q(p[0]).min(a), q(p[1]).min(a), q(p[2]).min(a), a]
}

/// Straight-alpha color from premultiplied components.
pub(crate) fn unpremultiply([r, g, b, a]: Premul) -> Color {
    if a <= 0.0 {
        return Color::TRANSPARENT;
    }
    let a = a.min(1.0);
    Color::new([(r / a).min(1.0), (g / a).min(1.0), (b / a).min(1.0), a])
}
