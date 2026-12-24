//! CSS box-shadow (sigma = blur / 2). Outer shadows are cut under non-opaque
//! fills; inset shadows are limited to the padding box. Two techniques:
//! Vello's analytic blurred rounded rect (one circular radius) and a Gaussian
//! blur filter layer over the exact shape (any per-corner radii). A direct draw
//! ([`crate::direct`]) also computes, with the filter's falloff, what the filter would blur.
use crate::color;
use crate::geometry::{self, Radii};
use crate::painter::Painter;
use crate::prepared::Cached;
use crate::stroke;
use fagent_layout::{SceneNode, Shadow};
use vello_common::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_common::kurbo::{BezPath, Rect, Shape, Vec2};
use vello_common::peniko::{Color, Fill};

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
    let shadows = n.shadow.iter().zip(cached.shadows).rev();
    let mut layers = 0;
    for (s, c) in shadows.filter(|(s, _)| s.inset == inset) {
        let Some(c) = color::solid_color(*c, alpha) else {
            continue;
        };
        p.set_paint(c.into());
        let how = How {
            faint: is_faint(c),
            ..how
        };
        layers += if inset {
            inner(p, s, padding, padding_r, how)
        } else {
            outer(p, n, cached, s, bounds, radius, how)
        };
    }
    layers
}

/// How this draw paints its shadows.
#[derive(Clone, Copy, Debug)]
pub(crate) struct How {
    pub shadows: Shadows,
    /// [`crate::EncodeOptions::direct`]: no layers where the blur can be computed.
    pub direct: bool,
    /// [`is_faint`], of the shadow being painted.
    pub faint: bool,
    /// Outer shadows end at this rect, in scene px.
    pub within: Option<Rect>,
}

impl How {
    /// The standard deviation to ask Vello for, when it computes this blur without a filter.
    fn computed(self, r: Radii, sigma: f64) -> Option<f64> {
        if analytic(self.shadows, r) {
            Some(sigma)
        } else if self.direct && self.faint && analytic(Shadows::Analytic, r) {
            // Vello 0.4 blurs a rounded rect by `std_dev / √2`.
            Some(sigma * std::f64::consts::SQRT_2)
        } else {
            None
        }
    }
}

/// Whether a computed blur of this color looks like the filter's. The formula is furthest from the
/// Gaussian on long boxes with a wide blur and on round ends: an opaque shadow is off by 22/255
/// there, and by 36/255 where the blur is under a device pixel, so one of 30% by 7 and 11.
fn is_faint(color: Color) -> bool {
    color::alpha(color) <= 0.302
}

/// Whether [`paint`] pushes no layer for `n`'s outer or `inset` shadows.
pub(crate) fn are_direct(
    n: &SceneNode,
    cached: Cached<'_>,
    alpha: f32,
    inset: bool,
    how: How,
) -> bool {
    let radius = match stroke::inside_edges(n) {
        Some(edges) if inset => edges.inner_r,
        _ => geometry::corners(n),
    };
    let mut shadows = n.shadow.iter().zip(cached.shadows);
    shadows.all(|(s, c)| {
        let Some(c) = color::solid_color(*c, alpha).filter(|_| s.inset == inset) else {
            return true;
        };
        let how = How {
            faint: is_faint(c),
            ..how
        };
        std_dev(s) <= 0.0 || how.computed(radius, std_dev(s)).is_some()
    })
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

fn analytic(how: Shadows, r: Radii) -> bool {
    let first = r[0][0];
    how == Shadows::Analytic
        && r.iter()
            .all(|c| (c[0] - first).abs() < 1e-3 && (c[1] - first).abs() < 1e-3)
}

pub(crate) fn std_dev(s: &Shadow) -> f64 {
    f64::from(s.blur.max(0.0)) / 2.0
}

fn blur(sigma: f64) -> Filter {
    Filter::from_primitive(FilterPrimitive::gaussian_blur(sigma as f32, EdgeMode::None))
}

fn outer<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    cached: Cached<'_>,
    s: &Shadow,
    bounds: Rect,
    radius: Radii,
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
    // CSS never paints an outer shadow under its own box. Skipping the cut is
    // invisible when the box fill is opaque, and saves a layer.
    let cut = !color::opaque(&n.fill, cached.fill);
    let computed = how.computed(r, sigma);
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
        let radius = geometry::single_radius(r);
        let area = how.within.map_or(reach, |within| reach.intersect(within));
        if area.width() > 0.0 && area.height() > 0.0 {
            let area = area.to_path(0.1);
            p.fill_blurred_rounded_rect_in(&area, &source, radius, sigma as f32, false);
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

fn inner<P: Painter>(p: &mut P, s: &Shadow, padding: Rect, padding_r: Radii, how: How) -> usize {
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
    let r = geometry::reduced(source, padding_r.map(|c| c.map(|v| (v - spread).max(0.0))));
    let sigma = std_dev(s);
    if let Some(sigma) = how.computed(r, sigma).filter(|_| sigma > 0.0) {
        let radius = geometry::single_radius(r);
        p.fill_blurred_rounded_rect_in(&box_path, &source, radius, sigma as f32, true);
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
