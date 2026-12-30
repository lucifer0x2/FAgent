//! Boxes that are drawn as rectangles as far as they are straight. Not part of `vello_gpu`, see
//! `vendor/README.md`.
//!
//! Strips cut a shape into rows of 4 px, at least three of them in each row of a box. A rectangle
//! is one instance, or five when its edges are not on whole pixels, and covers the same pixels. A
//! rare one is off by 1/255 all the same, and gradients may take the next color of their table.

#[cfg(test)]
pub(crate) mod tests;

use vello_common::kurbo::PathEl::{ClosePath, CurveTo, LineTo, MoveTo};
use vello_common::kurbo::{Affine, BezPath, Point, Rect};
use vello_common::tile::Tile;

/// Rows of strips that a rectangle has to take the place of.
const WORTH: f64 = 2.0;

/// `path` under `transform`, in device px, if it is a rectangle along the axes there that strips
/// draw. Turned by ever so little it is none: over the length of its sides that shows.
pub(crate) fn as_rect(path: &BezPath, transform: Affine) -> Option<Rect> {
    let [MoveTo(a), LineTo(b), LineTo(c), LineTo(d), ClosePath] = *path.elements() else {
        return None;
    };
    let [a, b, c, d] = [a, b, c, d].map(|point| transform * point);
    let across_first = (b.x, b.y, d.x, d.y) == (c.x, a.y, a.x, c.y);
    let down_first = (b.x, b.y, d.x, d.y) == (a.x, c.y, c.x, a.y);
    let is_rect = (across_first || down_first) && is_within_strips(a) && is_within_strips(c);
    let rect = Rect::from_points(a, c);
    (is_rect && !rect.is_zero_area()).then_some(rect)
}

/// Whether strips have numbers for `point`: their coordinates are `f32`s.
#[expect(clippy::cast_possible_truncation, reason = "it is what strips do")]
fn is_within_strips(point: Point) -> bool {
    (point.x as f32).is_finite() && (point.y as f32).is_finite()
}

/// `rect` as strips have it: its coordinates are `f32`s, and what a side covers of its pixels is
/// rounded to 255ths. The shaders round what it leaves of them, which is another 255th for a half.
#[expect(clippy::cast_possible_truncation, reason = "it is what strips do")]
pub(crate) fn as_strips_have_it(rect: Rect) -> Rect {
    let near = |at: f64| f64::from(at as f32);
    let rest = |covered: f64| 1.0 - near(near(covered) * 255.0 + 0.5).floor() / 255.0;
    let start = |at: f64| at.floor() + rest(1.0 - (at - at.floor()));
    let end = |at: f64| at.ceil() - rest(1.0 - (at.ceil() - at));
    Rect::new(
        start(near(rect.x0)),
        start(near(rect.y0)),
        end(near(rect.x1)),
        end(near(rect.y1)),
    )
}

/// What is left of `rect` within `clip`, if it covers the pixels its strips do within those of the
/// clip. A pixel on the edge of both has the product of their coverages there, which is less.
pub(crate) fn within(rect: Rect, clip: Rect) -> Option<Rect> {
    let alike = clip == clip.round() || clip.contains_rect(rect.expand());
    let left = rect.intersect(clip);
    (alike && !left.is_zero_area()).then_some(left)
}

/// A box with round corners, in device px. It is cut on whole pixels, so that none is in two of its
/// parts, and on whole tiles, so that the parts have no strips along the cuts.
pub(crate) struct RoundedBox {
    /// From the start of its upper edge clockwise: the edges' ends and the corners' controls.
    points: [Point; 16],
    /// The part between the corners.
    pub(crate) middle: Rect,
}

impl RoundedBox {
    /// `None` if `path` is something else, or has no straight part between upright sides.
    pub(crate) fn new(path: &BezPath, transform: Affine) -> Option<Self> {
        let [
            MoveTo(p0),
            LineTo(p1),
            CurveTo(p2, p3, p4),
            LineTo(p5),
            CurveTo(p6, p7, p8),
            LineTo(p9),
            CurveTo(p10, p11, p12),
            LineTo(p13),
            CurveTo(p14, p15, end),
            ClosePath,
        ] = *path.elements()
        else {
            return None;
        };
        let points = [
            p0, p1, p2, p3, p4, p5, p6, p7, p8, p9, p10, p11, p12, p13, p14, p15,
        ]
        .map(|point| transform * point);
        if end != p0 || !points.iter().all(|point| is_within_strips(*point)) {
            return None;
        }

        let (right, left) = (points[4].x, points[12].x);
        if points[5].x != right || points[13].x != left {
            return None;
        }
        // A curve stays within its controls, so nothing but the two sides is between these.
        let lowest = |at: [usize; 8]| at.map(|i| points[i].y).into_iter().fold(f64::MIN, f64::max);
        let highest = |at: [usize; 8]| at.map(|i| points[i].y).into_iter().fold(f64::MAX, f64::min);
        let tile = f64::from(Tile::HEIGHT);
        let top = (lowest([0, 1, 2, 3, 4, 13, 14, 15]) / tile).ceil() * tile;
        let bottom = (highest([5, 6, 7, 8, 9, 10, 11, 12]) / tile).floor() * tile;
        let middle = as_strips_have_it(Rect::new(left, top, right, bottom));
        // Two edges within one pixel are rounded one by one, and together by strips.
        let columns = middle.x1.ceil() - middle.x0.floor();
        (bottom > top && columns > 1.0).then_some(Self { points, middle })
    }

    /// Whether what is left of the middle in a view saves more than it costs.
    pub(crate) fn is_worth(visible: Rect) -> bool {
        visible.height() >= WORTH * f64::from(Tile::HEIGHT)
    }

    /// What is above the middle.
    pub(crate) fn upper(&self) -> BezPath {
        let p = &self.points;
        let y = self.middle.y0;
        [
            MoveTo(p[0]),
            LineTo(p[1]),
            CurveTo(p[2], p[3], p[4]),
            LineTo(Point::new(p[4].x, y)),
            LineTo(Point::new(p[13].x, y)),
            LineTo(p[13]),
            CurveTo(p[14], p[15], p[0]),
            ClosePath,
        ]
        .into_iter()
        .collect()
    }

    /// What is below the middle.
    pub(crate) fn lower(&self) -> BezPath {
        let p = &self.points;
        let y = self.middle.y1;
        [
            MoveTo(Point::new(p[5].x, y)),
            LineTo(p[5]),
            CurveTo(p[6], p[7], p[8]),
            LineTo(p[9]),
            CurveTo(p[10], p[11], p[12]),
            LineTo(Point::new(p[12].x, y)),
            ClosePath,
        ]
        .into_iter()
        .collect()
    }
}
