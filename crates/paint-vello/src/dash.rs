//! Dashed box strokes: the dashed centreline of the ring, stroked to a fill and drawn through a clip
//! to the solid ring, so the ring's edges and radii stay exact and dash ends run across the ring
//! (radially on rounded corners).
//! The pattern starts where the top-left corner ends and runs clockwise (SVG `<rect>`).
use crate::geometry;
use crate::painter::Painter;
use crate::stroke::{self, Edges};
use fagent_vector::{directions, Dashes};
use vello_common::kurbo::{
    self, BezPath, Cap, Circle, Join, ParamCurve, PathEl, PathSeg, Point, Rect, Shape, Stroke,
    StrokeOpts, Vec2,
};
use vello_common::peniko::Color;

/// Patterns finer than this many device px per period, or with more dashes than
/// [`MAX_DASHES`], draw as a solid ring at their mean coverage.
const MIN_PERIOD_PX: f64 = 2.0;
const MAX_DASHES: f64 = 4096.0;

/// `e` comes from a stroke with one width `w` and one color `c` (parsed, before
/// `alpha`) on every side. Returns the number of layers pushed.
pub(crate) fn paint<P: Painter>(
    p: &mut P,
    e: &Edges,
    c: Option<Color>,
    w: f64,
    (dashes, cap): (Dashes, Cap),
    alpha: f32,
    device_scale: f64,
) -> usize {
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
    if dashes.period() * device_scale < MIN_PERIOD_PX
        || dashes.along(2.0 * (mid.width() + mid.height())) > MAX_DASHES
    {
        stroke::ring(p, e, c, alpha * dashes.share(cap, w) as f32);
        return 0;
    }
    let centreline = centreline(mid, e, h);
    if dashes.first() >= centreline.perimeter(1e-3) {
        // One dash covers the whole loop: kurbo would stroke it as a closed path, which
        // leaves a hole at a rounded start corner.
        stroke::ring(p, e, c, alpha);
        return 0;
    }
    // Overshoot the ring by 2 device px per side; the clip draws the antialiased edges.
    // Only the dash width depends on the device scale, never where the dashes fall.
    let over = 2.0 / device_scale;
    let style = Stroke::new(w + 2.0 * over)
        .with_caps(Cap::Butt)
        .with_join(Join::Miter)
        .with_dashes(dashes.offset(), dashes.lengths().iter().copied());
    let tolerance = (0.1 / device_scale).clamp(1e-3, 0.5);
    let Some(color) = crate::color::solid_color(c, alpha) else {
        return 0;
    };
    let caps = match cap {
        Cap::Butt => BezPath::new(),
        _ => caps(&centreline, dashes, cap, h, over, tolerance),
    };
    let mut drawn = kurbo::stroke(centreline, &style, &StrokeOpts::default(), tolerance);
    drawn.extend(caps);
    p.push_clip_layer(&stroke::ring_path(e));
    p.set_paint(color.into());
    p.fill_path(&drawn);
    p.pop_layer();
    1
}

/// The round or square ends of the `dashes` along `line`, which is `h` away from both edges of the
/// ring. A round one has to be as wide as the ring and no more, unlike the dash it ends.
fn caps(line: &BezPath, dashes: Dashes, cap: Cap, h: f64, over: f64, tolerance: f64) -> BezPath {
    let mut out = BezPath::new();
    let mut end = |at: Point, along: Vec2| {
        if cap == Cap::Round {
            out.extend(Circle::new(at, h).path_elements(tolerance));
            return;
        }
        // It turns as the outline of a stroke does: they are filled as one.
        let (forward, side) = (along * h, along.turn_90() * (h + over));
        out.move_to(at - side);
        out.line_to(at - side + forward);
        out.line_to(at + side + forward);
        out.line_to(at + side);
        out.close_path();
    };
    let ends = kurbo::dash(line.iter(), dashes.offset(), dashes.lengths());
    let ends: BezPath = ends.collect();
    // The last segment, and the direction in which it ends.
    let mut last: Option<(PathSeg, Vec2)> = None;
    for segment in ends.segments() {
        let Some([begins, ends]) = directions(&segment) else {
            continue;
        };
        if last.is_none_or(|(last, _)| last.end() != segment.start()) {
            if let Some((last, along)) = last {
                end(last.end(), along);
            }
            end(segment.start(), -begins);
        }
        last = Some((segment, ends));
    }
    if let Some((last, along)) = last {
        end(last.end(), along);
    }
    out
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
