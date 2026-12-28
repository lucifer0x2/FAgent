//! How far the ink of a shape goes, strokes included: whether all of it stays on one side of a line.
//!
//! Worked out from the path and not from the outline of the stroke that painters fill: that is a
//! little off, more so on large paths, and takes far longer.
use super::merge;
use super::shapes::{directions, MITER_LIMIT};
use super::{Shape, Stroke};
use fagent_vector::{
    kurbo::{
        common::solve_quadratic, segments, CubicBez, ParamCurve, ParamCurveDeriv, PathEl, PathSeg,
        Point, Rect, Shape as _, Vec2,
    },
    scan,
};
use std::f64::consts::SQRT_2;

/// Every place that is at most `most` far in the direction `to`, which is one long.
pub(super) struct Side {
    pub to: Vec2,
    pub most: f64,
}

/// A shape in the form that [`Reach::is_within`] looks at.
pub(super) struct Reach {
    segments: Vec<Segment>,
    /// Subpaths without a length, which round and square caps make dots.
    dots: Vec<Point>,
    /// Around the path alone.
    bounds: Option<Rect>,
    stroke: Option<Stroke>,
    /// No ink is further than that from the path.
    around: f64,
}

struct Segment {
    curve: CubicBez,
    is_line: bool,
    /// Where it goes at its start and at its end, one long.
    ways: [Vec2; 2],
    /// Where the segment that it joins goes at its start; `None` for an end with a cap.
    next: Option<Vec2>,
    /// Its start has a cap.
    opens: bool,
}

impl Reach {
    /// Fails for path data that a vector does not take.
    pub fn new(shape: &Shape) -> Result<Self, String> {
        let path = scan(&shape.d).map_err(|error| error.to_string())?.outline;
        let (mut all, mut dots) = (Vec::new(), Vec::new());
        let is_move = |element: &PathEl| matches!(element, PathEl::MoveTo(_));
        for subpath in path.elements().chunk_by(|_, next| !is_move(next)) {
            let sides: Vec<(PathSeg, [Vec2; 2])> = segments(subpath.iter().copied())
                .filter_map(|segment| Some((segment, directions(segment)?)))
                .collect();
            if let ([], [PathEl::MoveTo(at), _, ..]) = (&sides[..], subpath) {
                dots.push(*at);
            }
            let is_closed = matches!(subpath.last(), Some(PathEl::ClosePath));
            let first = sides.first().filter(|_| is_closed);
            for (index, (segment, ways)) in sides.iter().enumerate() {
                all.push(Segment {
                    curve: segment.to_cubic(),
                    is_line: matches!(segment, PathSeg::Line(_)),
                    ways: *ways,
                    next: sides.get(index + 1).or(first).map(|(_, [start, _])| *start),
                    opens: index == 0 && !is_closed,
                });
            }
        }
        let boxes = all.iter().map(|segment| segment.curve.bounding_box());
        let boxes = boxes.chain(dots.iter().map(|dot| Rect::from_points(*dot, *dot)));
        Ok(Self {
            bounds: boxes.reduce(|all, next| all.union(next)),
            segments: all,
            dots,
            stroke: shape.stroke.clone(),
            around: shape.stroke.as_ref().map_or(0.0, merge::reach),
        })
    }

    /// Whether all ink is on this `side`. Segments that are too near to tell at once take one of
    /// `looks` each; without any left there is no answer.
    pub fn is_within(&self, side: &Side, looks: &mut usize) -> Option<bool> {
        let far = |point: Point| point.to_vec2().dot(side.to);
        let is_clear = |far: f64| far + self.around <= side.most;
        let Some(bounds) = self.bounds else {
            return Some(true);
        };
        let half = bounds.size().to_vec2() / 2.0;
        let corner = half.x * side.to.x.abs() + half.y * side.to.y.abs();
        if is_clear(far(bounds.center()) + corner) {
            return Some(true);
        }
        let dot = self.cap_reach();
        if dot > 0.0 && self.dots.iter().any(|at| far(*at) + dot > side.most) {
            return Some(false);
        }
        for segment in &self.segments {
            let c = &segment.curve;
            // A curve stays between its control points.
            if [c.p0, c.p1, c.p2, c.p3].iter().all(|p| is_clear(far(*p))) {
                continue;
            }
            *looks = looks.checked_sub(1)?;
            if self.furthest(segment, side.to) > side.most {
                return Some(false);
            }
        }
        Some(true)
    }

    /// How far the ink of `segment` goes in the direction `to`, with what is added at its ends.
    fn furthest(&self, segment: &Segment, to: Vec2) -> f64 {
        let far = |point: Point| point.to_vec2().dot(to);
        let half = self.stroke.as_ref().map_or(0.0, |s| s.width / 2.0);
        // The ends of a line across the path, half of the stroke to each side.
        let across = |way: Vec2| half * way.cross(to).abs();
        let curve = &segment.curve;
        let ([start, end], [from, till]) = (segment.ways, [far(curve.p0), far(curve.p3)]);
        let mut path = from.max(till);
        let mut ink = (from + across(start)).max(till + across(end));
        if !segment.is_line {
            for t in turns(curve, to) {
                let (at, way) = (far(curve.eval(t)), curve.deriv().eval(t).to_vec2());
                let length = way.hypot();
                // Without a direction it can turn there.
                let across = if length > 0.0 {
                    across(way / length)
                } else {
                    half
                };
                (path, ink) = (path.max(at), ink.max(at + across));
            }
        }
        let Some(stroke) = &self.stroke else {
            return path;
        };
        let cap = |out: Vec2| match stroke.cap {
            "round" if out.dot(to) >= 0.0 => half,
            "square" => across(out) + half * out.dot(to),
            _ => 0.0,
        };
        let added = match segment.next {
            Some(next) => half * corner(stroke.join, end, next).map_or(0.0, |tip| tip.dot(to)),
            None => cap(end),
        };
        ink = ink.max(till + added);
        // A round join is the part of a circle that lies outside: that way where the path turns back.
        let turns_back = end.dot(to) >= 0.0 && segment.next.is_some_and(|next| next.dot(to) <= 0.0);
        if stroke.join == "round" && turns_back {
            ink = ink.max(till + half);
        }
        if segment.opens {
            ink = ink.max(from + cap(-start));
        }
        // A dash can end anywhere, in any direction that the path has there.
        match stroke.dash {
            None => ink,
            Some(_) if segment.is_line => ink.max(path + cap(end).max(cap(-end))),
            Some(_) => ink.max(path + self.cap_reach()),
        }
    }

    /// How far a cap goes from the end of a line at most, whichever way that points.
    fn cap_reach(&self) -> f64 {
        self.stroke.as_ref().map_or(0.0, |stroke| match stroke.cap {
            "round" => stroke.width / 2.0,
            "square" => SQRT_2 * stroke.width / 2.0,
            _ => 0.0,
        })
    }
}

/// Where the tip of a miter is, seen from the corner, in halves of the stroke; `None` where there is
/// none.
fn corner(join: &str, end: Vec2, next: Vec2) -> Option<Vec2> {
    let (cross, dot) = (end.cross(next).abs(), end.dot(next));
    // A straight path has no corner, and one that turns back no tip.
    let is_pointed = cross > 1e-9 && 2.0 <= (1.0 + dot) * MITER_LIMIT * MITER_LIMIT;
    (join == "miter" && is_pointed).then(|| (end - next) / cross)
}

/// The places in `curve` where its stroke can go furthest in the direction `to`, but for its ends:
/// those where the curve turns back. A few more are for a curve that bends more tightly than its
/// stroke is wide, whose inner side can go further than its ends.
fn turns(curve: &CubicBez, to: Vec2) -> impl Iterator<Item = f64> {
    const PARTS: u32 = 8;
    let way = curve.deriv();
    let [a, b, c] = [way.p0, way.p1, way.p2].map(|point| point.to_vec2().dot(to));
    let turns = solve_quadratic(a, 2.0 * (b - a), a - 2.0 * b + c);
    let turns = turns.into_iter().filter(|t| (0.0..=1.0).contains(t));
    turns.chain((1..PARTS).map(|part| f64::from(part) / f64::from(PARTS)))
}

#[cfg(test)]
#[path = "reach_tests.rs"]
mod tests;
