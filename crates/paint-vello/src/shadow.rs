//! CSS box-shadow (sigma = blur / 2). Outer shadows are cut under non-opaque
//! fills; inset shadows are limited to the padding box. Two techniques:
//! Vello's analytic blurred rounded rect (one circular radius) and a Gaussian
//! blur filter layer over the exact shape (any per-corner radii). A direct draw
//! ([`crate::direct`]) also computes, with the filter's falloff, what the filter would blur.
//! Shadows of glyphs and paths are in [`cast`].
pub(crate) mod cast;
mod rows;
mod wide;

use crate::color;
use crate::direct::Part;
use crate::geometry::{self, Corners};
use crate::painter::Painter;
use crate::prepared::Cached;
use crate::stroke;
use fagent_layout::{SceneNode, Shadow};
pub(crate) use rows::Filled;
use vello_common::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_common::kurbo::{Affine, BezPath, Rect, Shape, Vec2};
use vello_common::peniko::{Compose, Fill};

/// Paints `n`'s outer or `inset` shadows; returns the number of layers pushed.
pub(crate) fn paint<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    cached: Cached<'_>,
    alpha: f32,
    inset: bool,
    how: How,
) -> usize {
    if !n.shadow.iter().any(|s| s.inset == inset) {
        return 0;
    }
    let bounds = geometry::rect(&n.bounds);
    let radius = geometry::corners(n);
    let edges = stroke::inside_edges(n);
    let (padding, padding_r) = edges.map_or((bounds, radius), |e| (e.inner, e.inner_r));
    let shadows = n.shadow.iter().zip(cached.shadows).enumerate().rev();
    let mut layers = 0;
    for (k, (s, c)) in shadows.filter(|(_, (s, _))| s.inset == inset) {
        if how.only.is_some_and(|only| only != k) {
            continue;
        }
        let Some(c) = color::solid_color(*c, alpha) else {
            continue;
        };
        p.set_paint(c.into());
        layers += if inset {
            inner(p, s, padding, padding_r, how)
        } else {
            // What is behind a bar or a pane is painted over what its shadow has there.
            let cut = !s.show_behind || n.backdrop().is_some();
            outer(p, (cached, cut), s, bounds, radius, how)
        };
    }
    layers
}

/// How this draw paints its shadows.
#[derive(Clone, Copy, Debug)]
pub(crate) struct How {
    pub shadows: Shadows,
    /// [`crate::EncodeOptions::direct`]: no layers but those of the filter.
    pub direct: bool,
    /// [`crate::direct`] found that these can be computed.
    pub computed: bool,
    /// [`crate::EncodeOptions::widest_blur`], and the scale it is compared at.
    pub widest: (f64, f64),
    /// Outer shadows end at this rect, in scene px.
    pub within: Option<Rect>,
    /// From scene px to device px.
    pub camera: Affine,
    /// One of the shadows of the node, by its place in the list.
    pub only: Option<usize>,
}

impl How {
    /// The standard deviation to ask Vello for, when it computes the blur of `s` without a filter.
    fn computed(self, r: Corners, s: &Shadow) -> Option<f64> {
        let sigma = std_dev(s);
        let (widest, scale) = self.widest;
        if sigma <= 0.0 {
            None
        } else if self.shadows == Shadows::Analytic && is_even(r) && is_as_round(r, scale) {
            Some(sigma)
        } else if self.computed || is_too_wide(s, scale, widest) {
            // What was found holds, also when a spread makes more of radii that were as good as the
            // same. Vello 0.4 blurs a rounded rect by `std_dev / √2`.
            Some(sigma * std::f64::consts::SQRT_2)
        } else {
            None
        }
    }

    /// Paints the blur of `source` with corners `r`, `sigma` being what Vello wants, over `area`,
    /// which lies in `reach`. Returns the number of layers pushed.
    fn paint_blur<P: Painter>(
        self,
        p: &mut P,
        area: &BezPath,
        reach: Rect,
        (source, r): (Rect, Corners),
        sigma: f64,
        invert: bool,
    ) -> usize {
        if is_even(r) {
            let radius = geometry::single_radius(r);
            p.fill_blurred_rounded_rect_in(area, &source, radius, sigma as f32, invert);
            return 0;
        }
        let parts = wide::quarters(source, r, reach, self.camera);
        let shown = |part: &&wide::Quarter| part.area.width() > 0.0 && part.area.height() > 0.0;
        let parts = parts.iter().filter(shown);
        let fill = |p: &mut P, part: &wide::Quarter| {
            p.push_clip_path(&part.area.to_path(0.1));
            let radius = part.radius as f32;
            p.fill_blurred_rounded_rect_in(area, &part.source, radius, sigma as f32, invert);
            p.pop_clip();
        };
        if !wide::is_askew(self.camera) {
            parts.for_each(|part| fill(p, part));
            return 0;
        }
        // The seams run through pixels, of which each side has a part: together they are all of it.
        let mut layers = 1;
        p.push_opacity_layer(1.0);
        for part in parts {
            p.push_blend_layer(Compose::Plus.into(), 1.0);
            fill(p, part);
            p.pop_layer();
            layers += 1;
        }
        p.pop_layer();
        layers
    }
}

/// Whether the filter for `s` would need a larger layer than there can be.
pub(crate) fn is_too_wide(s: &Shadow, scale: f64, widest: f64) -> bool {
    widest > 0.0 && std_dev(s) * scale > widest
}

/// Whether every corner has the same radius, as Vello needs to compute a blur. It takes smoothed
/// corners for round ones: [`is_as_round`], or an error that [`crate::direct`] counts.
pub(crate) fn is_even(r: Corners) -> bool {
    let first = r.radii()[0][0];
    r.radii()
        .iter()
        .all(|c| (c[0] - first).abs() < 1e-3 && (c[1] - first).abs() < 1e-3)
}

/// `s`, a shadow of `n`, as [`crate::direct`] sees it.
pub(crate) fn part(n: &SceneNode, s: &Shadow, alpha: f64) -> Part {
    let whole = Part::solid(area(n, s), alpha);
    if std_dev(s) <= 0.0 {
        return whole;
    }
    if s.inset {
        return whole.blurred();
    }
    let spread = f64::from(s.spread);
    let moved = geometry::rect(&n.bounds) + Vec2::new(f64::from(s.x), f64::from(s.y));
    Part {
        core: moved.inflate(spread, spread),
        sigma: std_dev(s),
        ..whole.blurred()
    }
}

/// Where `s`, a shadow of `n`, is drawn.
pub(crate) fn area(n: &SceneNode, s: &Shadow) -> Rect {
    let bounds = geometry::rect(&n.bounds);
    if s.inset {
        return bounds;
    }
    let reach = f64::from(s.spread) + 3.0 * std_dev(s) + 1.0;
    let moved = bounds + Vec2::new(f64::from(s.x), f64::from(s.y));
    moved.inflate(reach, reach)
}

/// Where `n`'s outer shadows are drawn.
pub(crate) fn extent(n: &SceneNode) -> Rect {
    let outer = n.shadow.iter().filter(|s| !s.inset);
    outer.fold(geometry::rect(&n.bounds), |all, s| all.union(area(n, s)))
}

/// How blurred shadows are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shadows {
    /// Gaussian blur filter layer over the exact shape: matches Chromium (default).
    #[default]
    Filter,
    /// Vello's analytic blurred rounded rect where every corner shares one radius
    /// (no offscreen layer, but a visibly sharper falloff); filter otherwise.
    Analytic,
}

/// Whether smoothed corners `r` are round ones at `scale`, to within a part of a pixel.
pub(crate) fn is_as_round(r: Corners, scale: f64) -> bool {
    r.from_round() * scale <= 0.25
}

pub(crate) fn std_dev(s: &Shadow) -> f64 {
    f64::from(s.blur.max(0.0)) / 2.0
}

pub(crate) fn blur(sigma: f64) -> Filter {
    Filter::from_primitive(FilterPrimitive::gaussian_blur(sigma as f32, EdgeMode::None))
}

fn outer<P: Painter>(
    p: &mut P,
    (cached, cut): (Cached<'_>, bool),
    s: &Shadow,
    bounds: Rect,
    radius: Corners,
    how: How,
) -> usize {
    let (dx, dy, spread) = (f64::from(s.x), f64::from(s.y), f64::from(s.spread));
    let source = Rect::new(
        bounds.x0 + dx - spread,
        bounds.y0 + dy - spread,
        bounds.x1 + dx + spread,
        bounds.y1 + dy + spread,
    );
    if source.width() <= 0.0 || source.height() <= 0.0 {
        return 0;
    }
    let r = geometry::reduced(source, color::spread_radii(radius, spread));
    let sigma = std_dev(s);
    let reach = source.inflate(3.0 * sigma + 1.0, 3.0 * sigma + 1.0);
    // CSS never paints an outer shadow under its own box, unless it is to show there. Skipping the
    // cut is invisible when the box fill is opaque, and saves a layer.
    let cut = cut && !cached.fills().any(|fill| fill.is_opaque());
    let computed = how.computed(r, s);
    let direct = how.direct && (sigma <= 0.0 || computed.is_some());
    if cut {
        let mut keep = reach.union(bounds).inflate(1.0, 1.0).to_path(0.1);
        keep.extend(cached.path().iter());
        p.set_fill_rule(Fill::EvenOdd);
        if direct {
            p.push_clip_path(&keep);
        } else {
            p.push_clip_layer(&keep);
        }
        p.set_fill_rule(Fill::NonZero);
    }
    let mut layers = usize::from(cut && !direct);
    if sigma <= 0.0 {
        let path = geometry::rounded(source, r);
        if let Some(within) = how.within {
            p.push_clip_path(&within.to_path(0.1));
            p.fill_path(&path);
            p.pop_clip();
        } else {
            p.fill_path(&path);
        }
    } else if let Some(sigma) = computed {
        let area = how.within.map_or(reach, |within| reach.intersect(within));
        if area.width() > 0.0 && area.height() > 0.0 {
            layers += how.paint_blur(p, &area.to_path(0.1), area, (source, r), sigma, false);
        }
    } else {
        layers += 1;
        p.push_filter_layer(blur(sigma));
        p.fill_path(&geometry::rounded(source, r));
        p.pop_layer();
    }
    if cut && direct {
        p.pop_clip();
    } else if cut {
        p.pop_layer();
    }
    layers
}

fn inner<P: Painter>(p: &mut P, s: &Shadow, padding: Rect, padding_r: Corners, how: How) -> usize {
    if padding.width() <= 0.0 || padding.height() <= 0.0 {
        return 0;
    }
    let (dx, dy, spread) = (f64::from(s.x), f64::from(s.y), f64::from(s.spread));
    let box_path = geometry::rounded(padding, geometry::reduced(padding, padding_r));
    let source = Rect::new(
        padding.x0 + dx + spread,
        padding.y0 + dy + spread,
        padding.x1 + dx - spread,
        padding.y1 + dy - spread,
    );
    if source.width() <= 0.0 || source.height() <= 0.0 {
        // The hole closed: the whole padding box is in shadow.
        p.fill_path(&box_path);
        return 0;
    }
    let smaller = |v: f64| (v - spread).max(0.0);
    let r = padding_r.with_radii(padding_r.radii().map(|c| c.map(smaller)));
    let r = geometry::reduced(source, r);
    let sigma = std_dev(s);
    if let Some(sigma) = how.computed(r, s) {
        return how.paint_blur(p, &box_path, padding, (source, r), sigma, true);
    }
    // The padding box minus the (offset) hole, blurred when needed.
    let grow = 3.0 * sigma + 1.0;
    let mut ring: BezPath = padding.union(source).inflate(grow, grow).to_path(0.1);
    geometry::append(&mut ring, source, r);
    let direct = how.direct && sigma <= 0.0;
    if direct {
        p.push_clip_path(&box_path);
    } else {
        p.push_clip_layer(&box_path);
    }
    if sigma > 0.0 {
        p.push_filter_layer(blur(sigma));
    }
    p.set_fill_rule(Fill::EvenOdd);
    p.fill_path(&ring);
    p.set_fill_rule(Fill::NonZero);
    if sigma > 0.0 {
        p.pop_layer();
    }
    if direct {
        p.pop_clip();
        return 0;
    }
    p.pop_layer();
    1 + usize::from(sigma > 0.0)
}
