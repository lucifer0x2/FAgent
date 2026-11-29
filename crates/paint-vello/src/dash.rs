//! Dashed box strokes: the dashed centreline of the ring, stroked to a fill with butt
//! ends and drawn through a clip to the solid ring, so the ring's edges and radii stay
//! exact and dash ends run across the ring (radially on rounded corners).
//! The pattern starts where the top-left corner ends and runs clockwise (SVG `<rect>`).
use crate::geometry::{self, Radii};
use crate::painter::Painter;
use crate::stroke::{self, Edges};
use vello_common::kurbo::{self, BezPath, Cap, Join, PathEl, Point, Rect, Stroke, StrokeOpts};

/// Patterns finer than this many device px per period, or with more periods than
/// [`MAX_PERIODS`], draw as a solid ring at the dash's mean coverage.
const MIN_PERIOD_PX: f64 = 2.0;
const MAX_PERIODS: f64 = 4096.0;

/// `e` comes from a stroke with one width `w` and one color `c` on every side.
pub(crate) fn paint<P: Painter>(
    p: &mut P,
    e: &Edges,
    c: &str,
    w: f64,
    dash: [f32; 2],
    alpha: f32,
    device_scale: f64,
) {
    let [on, off] = dash.map(f64::from);
    let period = on + off;
    let h = w / 2.0;
    let mid = Rect::new(
        e.outer.x0 + h,
        e.outer.y0 + h,
        e.outer.x1 - h,
        e.outer.y1 - h,
    );
    if mid.width() <= 0.0 || mid.height() <= 0.0 {
        // The ring has no hole: nothing to run a dash along.
        return stroke::ring(p, e, c, alpha);
    }
    if period * device_scale < MIN_PERIOD_PX
        || 2.0 * (mid.width() + mid.height()) / period > MAX_PERIODS
    {
        return stroke::ring(p, e, c, alpha * (on / period) as f32);
    }
    // Overshoot the ring by 2 device px per side; the clip draws the antialiased edges.
    let width = w + 4.0 / device_scale;
    let mid_r: Radii = e.outer_r.map(|r| {
        let r = [r[0] - h, r[1] - h];
        // A centreline radius below half the stroke would invert the inner offset:
        // keep that corner sharp (mitred); the clip restores the outer curve.
        if r[0] < width / 2.0 || r[1] < width / 2.0 {
            [0.0; 2]
        } else {
            r
        }
    });
    let centreline = without_empty(&geometry::rounded(mid, geometry::reduced(mid, mid_r)));
    let style = Stroke::new(width)
        .with_caps(Cap::Butt)
        .with_join(Join::Miter)
        .with_dashes(0.0, [on, off]);
    let tolerance = (0.1 / device_scale).clamp(1e-3, 0.5);
    let dashes = kurbo::stroke(centreline, &style, &StrokeOpts::default(), tolerance);
    let Some(color) = crate::color::solid(c, alpha) else {
        return;
    };
    p.push_clip_layer(&stroke::ring_path(e));
    p.set_paint(color.into());
    p.fill_path(&dashes);
    p.pop_layer();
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
