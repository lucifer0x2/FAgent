//! CSS box-shadow (sigma = blur / 2). Outer shadows are cut under non-opaque
//! fills; inset shadows are limited to the padding box. Two techniques:
//! Vello's computed blur of a box with round corners, and a Gaussian blur filter
//! layer over the exact shape. Which of them a direct draw takes, [`crate::direct`] says.
//! Shadows of glyphs and paths are in [`cast`].
pub(crate) mod cast;
mod rows;

use crate::color;
use crate::direct::{Computed, Part};
use crate::geometry::{self, Corners};
use crate::painter::Painter;
use crate::prepared::Cached;
use crate::stroke;
use fagent_layout::{SceneNode, Shadow};
pub(crate) use rows::Filled;
use vello_common::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_common::kurbo::{Affine, BezPath, Rect, Shape, Vec2};
use vello_common::peniko::Fill;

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
    for (k, (s, own)) in shadows.filter(|(_, (s, _))| s.inset == inset) {
        if how.only.is_some_and(|only| only != k) {
            continue;
        }
        let Some(c) = color::solid_color(*own, alpha) else {
            continue;
        };
        p.set_paint(c.into());
        let found = own.is_some_and(|own| how.computed.has(n, s, own, how.widest.1));
        layers += if inset {
            inner(p, (s, found), padding, padding_r, how)
        } else {
            // What is behind a bar or a pane is painted over what its shadow has there.
            let cut = !s.show_behind || n.backdrop().is_some();
            outer(p, (cached, cut), (s, found), bounds, radius, how)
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
    /// Which of them [`crate::direct`] found can be computed.
    pub computed: Computed,
    /// [`crate::EncodeOptions::widest_blur`], and the scale it is compared at, that of the plan.
    pub widest: (f64, f64),
    /// Outer shadows end at this rect, in scene px.
    pub within: Option<Rect>,
    /// From scene px to device px.
    pub camera: Affine,
    /// One of the shadows of the node, by its place in the list.
    pub only: Option<usize>,
}

impl How {
    /// Whether Vello computes the blur of `s`, a box with corners `r`, without a filter; `found` when
    /// it is one of [`How::computed`].
    fn computes(self, r: Corners, (s, found): (&Shadow, bool)) -> bool {
        let (widest, scale) = self.widest;
        let analytic = self.shadows == Shadows::Analytic && is_circular(r) && is_as_round(r, scale);
        // What was found holds, also when a spread makes more of radii that were as good as the same.
        std_dev(s) > 0.0 && (analytic || found || is_too_wide(s, scale, widest))
    }
}

/// Paints the blur of `source` with corners `r` over `area`.
fn paint_blur<P: Painter>(
    p: &mut P,
    area: &BezPath,
    (source, r): (Rect, Corners),
    s: &Shadow,
    invert: bool,
) {
    let corners = geometry::blurred(r);
    p.fill_blurred_rounded_rect_in(area, &source, corners, std_dev(s) as f32, invert);
}

/// Whether the filter for `s` would need a larger layer than there can be.
pub(crate) fn is_too_wide(s: &Shadow, scale: f64, widest: f64) -> bool {
    widest > 0.0 && std_dev(s) * scale > widest
}

/// Whether every corner is as wide as it is high, as Vello needs to compute a blur. It takes smoothed
/// corners for round ones: [`is_as_round`], or an error that [`crate::direct`] counts.
pub(crate) fn is_circular(r: Corners) -> bool {
    r.radii().iter().all(|c| (c[0] - c[1]).abs() < 1e-3)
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
    /// Vello's computed blur where every corner is round (no offscreen layer); filter otherwise.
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
    (s, found): (&Shadow, bool),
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
    let computed = how.computes(r, (s, found));
    let direct = how.direct && (sigma <= 0.0 || computed);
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
    } else if computed {
        let area = how.within.map_or(reach, |within| reach.intersect(within));
        if area.width() > 0.0 && area.height() > 0.0 {
            paint_blur(p, &area.to_path(0.1), (source, r), s, false);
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

fn inner<P: Painter>(
    p: &mut P,
    (s, found): (&Shadow, bool),
    padding: Rect,
    padding_r: Corners,
    how: How,
) -> usize {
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
    if how.computes(r, (s, found)) {
        paint_blur(p, &box_path, (source, r), s, true);
        return 0;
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
