//! Dashed box strokes: the dashed centreline of the ring, stroked to a fill with butt
//! ends and drawn through a clip to the solid ring, so the ring's edges and radii stay
//! exact and dash ends run across the ring (radially on rounded corners).
//! The pattern starts where the top-left corner ends and runs clockwise (SVG `<rect>`).
use crate::geometry;
use crate::painter::Painter;
use crate::stroke::{self, Edges};
use vello_common::kurbo::{
    self, BezPath, Cap, Join, PathEl, Point, Rect, Shape, Stroke, StrokeOpts,
};
use vello_common::peniko::Color;

/// Patterns finer than this many device px per period, or with more periods than
/// [`MAX_PERIODS`], draw as a solid ring at the dash's mean coverage.
const MIN_PERIOD_PX: f64 = 2.0;
const MAX_PERIODS: f64 = 4096.0;

/// `e` comes from a stroke with one width `w` and one color `c` (parsed, before
/// `alpha`) on every side. Returns the number of layers pushed.
pub(crate) fn paint<P: Painter>(
    p: &mut P,
    e: &Edges,
    c: Option<Color>,
    w: f64,
    dash: [f32; 2],
    alpha: f32,
    device_scale: f64,
) -> usize {
    let [on, off] = dash.map(f64::from);
    let period = on + off;
    let h = w / 2.0;
    let mid = Rect::new(
        e.outer.x0 + h,
        e.outer.y0 + h,
        e.outer.x1 - h,
        e.outer.y1 - h,
    );
    if mid.width() <= 0.0
        || mid.height() <= 0.0
        || e.inner.width() <= 0.0
        || e.inner.height() <= 0.0
    {
        // The ring has no hole: nothing to run a dash along (and a dash would notch the
        // filled square at its corners).
        stroke::ring(p, e, c, alpha);
        return 0;
    }
    if period * device_scale < MIN_PERIOD_PX
        || 2.0 * (mid.width() + mid.height()) / period > MAX_PERIODS
    {
        stroke::ring(p, e, c, alpha * (on / period) as f32);
        return 0;
    }
    let centreline = centreline(mid, e, h);
    if on >= centreline.perimeter(1e-3) {
        // One dash covers the whole loop: kurbo would stroke it as a closed path, which
        // leaves a hole at a rounded start corner.
        stroke::ring(p, e, c, alpha);
        return 0;
    }
    // Overshoot the ring by 2 device px per side; the clip draws the antialiased edges.
    // Only the dash width depends on the device scale, never where the dashes fall.
    let style = Stroke::new(w + 4.0 / device_scale)
        .with_caps(Cap::Butt)
        .with_join(Join::Miter)
        .with_dashes(0.0, [on, off]);
    let tolerance = (0.1 / device_scale).clamp(1e-3, 0.5);
    let dashes = kurbo::stroke(centreline, &style, &StrokeOpts::default(), tolerance);
    let Some(color) = crate::color::solid_color(c, alpha) else {
        return 0;
    };
    p.push_clip_layer(&stroke::ring_path(e));
    p.set_paint(color.into());
    p.fill_path(&dashes);
    p.pop_layer();
    1
}

/// The ring's centreline `mid` with the outer radii less half the width `h`. A centreline
/// radius below `h` would invert the inner offset inside the ring: that corner stays sharp
/// (mitred) and the clip restores the outer curve. A radius of at least `h` can only invert
/// the overshoot beyond the ring's inner edge, which the clip removes.
pub(crate) fn centreline(mid: Rect, e: &Edges, h: f64) -> BezPath {
    let mid_r = e.outer_r.radii().map(|r| {
        let r = [r[0] - h, r[1] - h];
        if r[0] < h || r[1] < h {
            [0.0; 2]
        } else {
            r
        }
    });
    let mid_r = geometry::reduced(mid, e.outer_r.with_radii(mid_r));
    without_empty(&geometry::rounded(mid, mid_r))
}

/// Drops zero-length segments (square corners, pill sides), which have no tangent.
fn without_empty(path: &BezPath) -> BezPath {
    let mut out = BezPath::new();
    let mut at = Point::ZERO;
    for el in path.elements() {
        match *el {
            PathEl::LineTo(q) if q == at => continue,
            PathEl::CurveTo(a, b, q) if a == at && b == at && q == at => continue,
            PathEl::MoveTo(q)
            | PathEl::LineTo(q)
            | PathEl::QuadTo(_, q)
            | PathEl::CurveTo(_, _, q) => {
                at = q;
            }
            PathEl::ClosePath => {}
        }
        out.push(*el);
    }
    out
}
