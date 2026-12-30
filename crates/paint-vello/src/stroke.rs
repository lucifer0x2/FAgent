//! CSS borders: an even-odd ring between the outer and inner rounded rects, and
//! per-side colors as the ring clipped to each side's wedge (as Chrome draws them). One paint
//! for every side runs over the node's box, as its fill does; one that is stretched, an image or a mesh, over
//! the outer edge of the stroke.
//! A uniform stroke with `dash` is drawn by [`crate::dash`]. A node's strokes (`stroke`,
//! then `extraStrokes`) are each placed at the node edge by their own align and painted
//! in order, bottom first.
use crate::color;
use crate::dash::Dashed;
use crate::geometry::{self, Corners};
use crate::paint::{Brushes, Images, Parsed};
use crate::painter::Painter;
use crate::prepared::Cached;
use fagent_layout::{SceneNode, SceneStroke};
use vello_common::kurbo::{Affine, BezPath, Rect};
use vello_common::peniko::Color;

pub(crate) struct Edges {
    pub outer: Rect,
    pub inner: Rect,
    pub outer_r: Corners,
    pub inner_r: Corners,
    /// Per corner [horizontal width, vertical width].
    pub k: [[f64; 2]; 4],
}

/// The ring of stroke `s`, one of `n`'s strokes.
pub(crate) fn edges(n: &SceneNode, s: &SceneStroke) -> Option<Edges> {
    edges_for(n, s.width, &s.align)
}

/// How many of `n`'s strokes paint a ring (each one is a separate paint for group opacity).
pub(crate) fn painted(n: &SceneNode) -> usize {
    n.strokes()
        .filter(|s| outer(n, s.width, &s.align).is_some())
        .count()
}

/// The padding box edge of `n`: inside the widest inside stroke on each side.
pub(crate) fn inside_edges(n: &SceneNode) -> Option<Edges> {
    let mut inside = n.strokes().filter(|s| s.align == "inside").peekable();
    inside.peek()?;
    let width = inside.fold([0.0_f32; 4], |acc, s| {
        std::array::from_fn(|i| acc[i].max(s.width[i]))
    });
    edges_for(n, width, "inside")
}

/// The outer rect of a ring with `width` and `align` on `n`, when it paints at all.
fn outer(n: &SceneNode, width: [f32; 4], align: &str) -> Option<Rect> {
    if !width.iter().any(|w| *w > 0.0) {
        return None;
    }
    let [t, r, b, l] = width.map(f64::from);
    let f = align_factor(align);
    let bounds = geometry::rect(&n.bounds);
    let outer = Rect::new(
        bounds.x0 - l * f,
        bounds.y0 - t * f,
        bounds.x1 + r * f,
        bounds.y1 + b * f,
    );
    (outer.width() > 0.0 && outer.height() > 0.0).then_some(outer)
}

fn align_factor(align: &str) -> f64 {
    match align {
        "outside" => 1.0,
        "center" => 0.5,
        _ => 0.0,
    }
}

fn edges_for(n: &SceneNode, width: [f32; 4], align: &str) -> Option<Edges> {
    let outer = outer(n, width, align)?;
    let [t, r, b, l] = width.map(f64::from);
    let f = align_factor(align);
    let k = [[l, t], [r, t], [r, b], [l, b]];
    let corners = geometry::corners(n);
    let radii = corners.radii();
    let outer_r = std::array::from_fn(|i| {
        if radii[i][0] > 0.0 {
            [radii[i][0] + k[i][0] * f, radii[i][1] + k[i][1] * f]
        } else {
            [0.0; 2]
        }
    });
    let inner = Rect::new(outer.x0 + l, outer.y0 + t, outer.x1 - r, outer.y1 - b);
    let inner_r = std::array::from_fn(|i| {
        [
            (outer_r[i][0] - k[i][0]).max(0.0),
            (outer_r[i][1] - k[i][1]).max(0.0),
        ]
    });
    Some(Edges {
        outer,
        inner,
        outer_r: corners.with_radii(outer_r),
        inner_r: corners.with_radii(inner_r),
        k,
    })
}

/// Outer outline plus the inner outline in the opposite direction, filled non-zero.
/// A zero-width side makes both outlines share that edge; opposite windings cancel
/// its antialiased coverage exactly, whereas even-odd turns two half-covered pixels
/// into a full one (a hairline on sides that must stay unpainted).
pub(crate) fn ring_path(e: &Edges) -> BezPath {
    let mut p = BezPath::with_capacity(2 * e.outer_r.elements());
    geometry::append(&mut p, e.outer, e.outer_r);
    if e.inner.width() > 0.0 && e.inner.height() > 0.0 {
        // Overlapping inner ellipses are reduced again here; tiny-skia keeps them
        // and clips instead. Visible only for very wide borders on small boxes.
        let inner = geometry::rounded(e.inner, geometry::reduced(e.inner, e.inner_r));
        p.extend(inner.reverse_subpaths());
    }
    p
}

/// What a ring is painted with, before any alpha.
#[derive(Clone, Copy)]
pub(crate) enum Ink<'a> {
    Color(Option<Color>),
    /// Placed in a box.
    Paint(Parsed<'a>, Rect, &'a Images<'a>),
}

impl Ink<'_> {
    pub fn shows(self, alpha: f32) -> bool {
        match self {
            Self::Color(color) => color::solid_color(color, alpha).is_some(),
            Self::Paint(..) => alpha > 0.0,
        }
    }

    pub fn brushes(self, alpha: f32) -> Brushes {
        match self {
            Self::Color(color) => Brushes::solid(color, alpha),
            Self::Paint(paint, over, images) => paint.brushes(over, alpha, images),
        }
    }

    /// Fills what `path` makes, if anything of it shows. Returns the number of layers pushed.
    fn fill<P: Painter>(self, p: &mut P, alpha: f32, path: impl FnOnce() -> BezPath) -> usize {
        let brushes = self.brushes(alpha);
        if matches!(brushes, Brushes::None) {
            return 0;
        }
        let path = path();
        brushes.paint(p, |p, _| p.fill_path(&path))
    }
}

/// Returns the number of layers pushed, which only some paints need.
pub(crate) fn ring<P: Painter>(p: &mut P, e: &Edges, ink: Ink<'_>, alpha: f32) -> usize {
    ink.fill(p, alpha, || ring_path(e))
}

/// Painted after descendants, outside the node's own clip: every stroke in order, bottom
/// first. The transform is the camera, with the scale of that, before and after. Returns the
/// number of layers pushed (dash clips, per-side wedge clips, paints).
pub(crate) fn paint<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    c: Cached<'_>,
    images: &Images,
    alpha: f32,
    camera: (Affine, f64),
) -> usize {
    let bounds = geometry::rect(&n.bounds);
    n.strokes()
        .zip(c.strokes.as_chunks::<4>().0)
        .zip(c.stroke_paints())
        .enumerate()
        .map(|(i, ((s, colors), paint))| {
            let dashed = c.rings.get(i).and_then(Option::as_deref);
            let paint = paint.map(|paint| {
                let all = outer(n, s.width, &s.align).filter(|_| paint.paint.is_stretched());
                Ink::Paint(paint, all.unwrap_or(bounds), images)
            });
            paint_one(p, n, (s, dashed), (colors, paint), alpha, camera)
        })
        .sum()
}

/// Everything `n`'s strokes may cover.
pub(crate) fn extent(n: &SceneNode) -> Rect {
    let bounds = geometry::rect(&n.bounds);
    let rings = n.strokes().filter_map(|s| outer(n, s.width, &s.align));
    rings.fold(bounds, |a, b| a.union(b))
}

/// Whether [`paint`] draws `s` as one ring, without a layer.
pub(crate) fn is_ring(s: &SceneStroke) -> bool {
    let mut painted = (0..4).filter(|i| s.width[*i] > 0.0);
    let first = painted.next();
    let mut one = || painted.all(|i| Some(&s.color[i]) == first.map(|f| &s.color[f]));
    s.uniform_dash().is_none() && (s.paint.is_some() || one())
}

/// One stroke with its dashes; `colors` are its 4 parsed side colors, `paint` what is there in place of
/// them.
fn paint_one<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    (s, dashed): (&SceneStroke, Option<&Dashed>),
    (colors, paint): (&[Option<Color>], Option<Ink<'_>>),
    alpha: f32,
    camera: (Affine, f64),
) -> usize {
    let Some(e) = edges(n, s) else {
        return 0;
    };
    let ink = |color| paint.unwrap_or(Ink::Color(color));
    let (_, device_scale) = camera;
    if let Some(dashed) = dashed {
        return dashed.paint(p, &e, ink(colors[0]), alpha, camera);
    }
    // A dash with per-side widths or colors (rejected upstream) draws solid.
    let mut painted = (0..4).filter(|i| s.width[*i] > 0.0);
    let first = painted.next().expect("edges require a painted side");
    // Same strings, not same parsed colors: `#fff` and `#ffffff` still draw per side.
    if paint.is_some() || painted.all(|i| s.color[i] == s.color[first]) {
        ring(p, &e, ink(colors[first]), alpha)
    } else {
        sides(p, &e, s, colors, alpha, device_scale)
    }
}

fn wedges(e: &Edges) -> [[[f64; 2]; 4]; 4] {
    let corners = |r: Rect| [[r.x0, r.y0], [r.x1, r.y0], [r.x1, r.y1], [r.x0, r.y1]];
    let o = corners(e.outer);
    let mut inner = corners(e.inner);
    for i in 0..4 {
        let [h, v] = e.k[i];
        let [rx, ry] = e.inner_r.radii()[i];
        let t = if rx > 0.0 && ry > 0.0 && h + v > 0.0 {
            1.0 / (h / rx + v / ry)
        } else {
            0.0
        };
        inner[i][0] += (inner[i][0] - o[i][0]) * t;
        inner[i][1] += (inner[i][1] - o[i][1]) * t;
    }
    std::array::from_fn(|n| {
        let m = (n + 1) % 4;
        [o[n], o[m], inner[m], inner[n]]
    })
}

const NORMAL: [[f64; 2]; 4] = [[0.0, -1.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]];

/// Transparent sides first; opaque neighbours push the seam one device pixel so
/// antialiased wedge edges do not leave a hairline gap.
fn sides<P: Painter>(
    p: &mut P,
    e: &Edges,
    s: &SceneStroke,
    colors: &[Option<Color>],
    alpha: f32,
    device_scale: f64,
) -> usize {
    let a: [f32; 4] = std::array::from_fn(|i| colors[i].map_or(0.0, color::alpha));
    let mut order: Vec<usize> = (0..4).filter(|n| s.width[*n] > 0.0).collect();
    order.sort_by(|x, y| {
        a[*x]
            .total_cmp(&a[*y])
            .then((x % 2).cmp(&(y % 2)))
            .then(x.cmp(y))
    });
    let mut rank = [4; 4];
    for (i, n) in order.iter().enumerate() {
        rank[*n] = i;
    }
    let d = if order.iter().all(|n| a[*n] == 1.0) {
        1.0 / device_scale
    } else {
        0.0
    };
    let parts = wedges(e);
    let layers = order.len();
    for n in order {
        let shift = |pt: [f64; 2], m: usize, corner: usize, out: f64| {
            let same = s.width[m] == 0.0 || s.color[m] == s.color[n];
            let [rx, ry] = e.outer_r.radii()[corner];
            let square = rx == 0.0 || ry == 0.0;
            let s = if same || (square && rank[m] > rank[n]) {
                d
            } else {
                0.0
            };
            std::array::from_fn(|i| pt[i] + s * (NORMAL[m][i] - NORMAL[n][i] + out * NORMAL[n][i]))
        };
        let [a, b, c, f] = parts[n];
        let (prev, next) = ((n + 3) % 4, (n + 1) % 4);
        let wedge = geometry::polygon(&[
            shift(a, prev, n, 2.0),
            shift(b, next, next, 2.0),
            shift(c, next, next, 0.0),
            shift(f, prev, n, 0.0),
        ]);
        p.push_clip_layer(&wedge);
        ring(p, e, Ink::Color(colors[n]), alpha);
        p.pop_layer();
    }
    layers
}
