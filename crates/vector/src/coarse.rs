//! What a stroke costs, and a cheaper one for what costs too much. kurbo makes 2 to 10 pieces of
//! most curves of an icon, but up to 500 of one that begins or ends without a direction, and 16 KiB
//! hold a thousand of those. A stroke along lines costs next to nothing.
//!
//! Work is counted, not timed, so a scene looks the same every time. One is a piece of an outline
//! that kurbo has fitted to a curve, about half a microsecond.
use kurbo::{segments, BezPath, ParamCurve, PathEl, PathSeg, Point, Vec2};

/// The most that kurbo takes for a curve, and for one with a control point at its end.
const CURVE: usize = 64;
const HOOK: usize = 640;
/// For each period of a dash.
pub(crate) const DASH: usize = 8;
/// For each corner.
pub(crate) const JOIN: usize = 4;
/// How much further from the path the lines of a coarse stroke may be than a fine one.
pub(crate) const COARSER: f64 = 4.0;
/// However little work is left: lines for a path, more for each of its curves, and the least for one.
const LINES: usize = 8;
const PIECES: usize = 4;
const LEAST: f64 = 2.0;

/// The most that the stroke of `subpath` can take.
pub(crate) fn work(subpath: &[PathEl], dashes: usize) -> usize {
    let work = segments(subpath.iter().copied()).map(|segment| match segment {
        PathSeg::Line(_) => 1,
        curve => {
            let c = curve.to_cubic();
            let arms = (c.p1 - c.p0).hypot().min((c.p3 - c.p2).hypot());
            let size = (c.p2 - c.p1).hypot().max((c.p3 - c.p0).hypot());
            if arms < 0.01 * size {
                HOOK
            } else {
                CURVE
            }
        }
    });
    work.sum::<usize>() + DASH * dashes
}

pub(crate) fn has_curves(subpath: &[PathEl]) -> bool {
    let is_curve = |el: &PathEl| matches!(el, PathEl::QuadTo(..) | PathEl::CurveTo(..));
    subpath.iter().any(is_curve)
}

/// How a path becomes lines: `share` of what `tolerance` asks for.
#[derive(Clone, Copy)]
pub(crate) struct Coarse {
    tolerance: f64,
    share: f64,
}

impl Coarse {
    /// For all of `path`, with about `most` lines or, when that is less, a few for each curve. Large
    /// curves get more of them.
    pub fn new(path: &BezPath, tolerance: f64, most: usize) -> Self {
        let whole = Self {
            tolerance,
            share: 1.0,
        };
        let curves = path.segments().filter(|s| !matches!(s, PathSeg::Line(_)));
        let (count, all) = curves.fold((0, 0.0), |(count, all), curve| {
            (count + 1, all + whole.pieces(&curve))
        });
        let most = most.max(LINES + PIECES * count) as f64;
        let share = if all > most { most / all } else { 1.0 };
        Self { tolerance, share }
    }

    /// By Wang's formula, as in `lines`.
    pub fn pieces(&self, segment: &PathSeg) -> f64 {
        let PathSeg::Line(_) = segment else {
            let c = segment.to_cubic();
            let bend = |a: Point, b: Point, c: Point| ((a - b) + (c - b)).hypot();
            let most = bend(c.p0, c.p1, c.p2).max(bend(c.p1, c.p2, c.p3));
            let pieces = (0.75 * most / self.tolerance).sqrt() * self.share;
            return pieces.ceil().max(LEAST);
        };
        1.0
    }

    /// `subpath` as lines, and its corners, for joins.
    pub fn lines(&self, subpath: &[PathEl]) -> (BezPath, Vec<Corner>) {
        let mut lines = BezPath::new();
        let mut sides: Vec<PathSeg> = Vec::new();
        lines.extend(subpath.first().copied());
        for segment in segments(subpath.iter().copied()) {
            let pieces = self.pieces(&segment);
            let between = (1..pieces as usize).map(|i| segment.eval(i as f64 / pieces));
            between.for_each(|place| lines.line_to(place));
            lines.line_to(segment.end());
            sides.push(segment);
        }
        let closed = matches!(subpath.last(), Some(PathEl::ClosePath));
        if closed {
            lines.close_path();
        }
        let first = sides.first().copied().filter(|_| closed);
        let next = sides.iter().skip(1).copied().chain(first);
        let corners = sides.iter().zip(next).filter_map(|(side, next)| {
            Some(Corner {
                at: side.end(),
                before: directions(side)?[1],
                after: directions(&next)?[0],
            })
        });
        let corners = corners.collect();
        (lines, corners)
    }
}

/// Of a segment where it begins and where it ends. `None` when it has no length.
pub fn directions(segment: &PathSeg) -> Option<[Vec2; 2]> {
    let c = segment.to_cubic();
    let first = [c.p1 - c.p0, c.p2 - c.p0, c.p3 - c.p0];
    let last = [c.p3 - c.p2, c.p3 - c.p1, c.p3 - c.p0];
    let known = |ways: [Vec2; 3]| ways.into_iter().find(|way| way.hypot2() > 1e-18);
    Some([known(first)?.normalize(), known(last)?.normalize()])
}

/// Where two segments meet, with their directions.
pub(crate) struct Corner {
    at: Point,
    before: Vec2,
    after: Vec2,
}

impl Corner {
    /// What a miter adds to a round join, as long as `limit` allows one. The lines within a curve
    /// need round joins, so a coarse stroke has them everywhere, also instead of bevels, and gets its
    /// miters from here.
    pub fn miter(&self, half: f64, limit: f64) -> Option<[PathEl; 5]> {
        let (one, two) = (self.before, self.after);
        let (cross, dot) = (one.cross(two), one.dot(two));
        let is_nearly_straight = dot > 0.0 && cross.abs() < 0.05;
        if 2.0 >= (1.0 + dot) * limit * limit || is_nearly_straight {
            return None;
        }
        // The outer side, and the order in which it turns as the outside of a stroke.
        let side = if cross > 0.0 { -half } else { half };
        let mut ends = [one.turn_90() * side, two.turn_90() * side];
        let tip = self.at + (ends[0] + ends[1]) / (1.0 + dot);
        if cross < 0.0 {
            ends.reverse();
        }
        Some([
            PathEl::MoveTo(self.at),
            PathEl::LineTo(self.at + ends[0]),
            PathEl::LineTo(tip),
            PathEl::LineTo(self.at + ends[1]),
            PathEl::ClosePath,
        ])
    }
}

#[cfg(test)]
#[path = "coarse_tests.rs"]
mod tests;
