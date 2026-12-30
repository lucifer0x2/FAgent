//! Strokes whose width changes along the path: one polygon for each subpath. From its start to its end
//! the width goes in a straight line from one share of the stroke's to the other, by length.
//!
//! kurbo has strokes of one width only. Here the path becomes lines first, as for a stroke that is too
//! much work, and the outline goes along their one side and back along the other.
use crate::coarse::{directions, Coarse};
use crate::outline::StrokeStyle;
use kurbo::{segments, BezPath, Cap, Join, Line, ParamCurve, PathEl, Point, Vec2};
use std::f64::consts::PI;

/// The most pieces of a round join or half a cap, and as many when there is no work left.
const MOST_PIECES: f64 = 64.0;
const LEAST_PIECES: f64 = 4.0;

/// What `cos` is at least where one piece of a curve goes on in the next: a turn of 6 degrees.
const SMOOTH: f64 = 0.9945;

/// A place on the way and half the width there.
#[derive(Clone, Copy)]
struct Stop {
    at: Point,
    half: f64,
    /// The path itself turns here, which gets the join of the stroke.
    corner: bool,
}

/// The way from one stop to the next.
#[derive(Clone, Copy)]
struct Leg {
    from: Stop,
    to: Stop,
    /// To the side that is outlined first, of length 1.
    side: Vec2,
}

impl Leg {
    /// Its edge on the first side, or on the other one.
    fn edge(&self, first: bool) -> Line {
        let side = if first { self.side } else { -self.side };
        Line::new(
            self.from.at + side * self.from.half,
            self.to.at + side * self.to.half,
        )
    }
}

/// Appends the stroke of `subpath`, which goes from the first to the second of `shares` of the width of
/// `style`, to `out`, and returns its area. `coarse` says how it becomes lines, and `tolerance` how far
/// round joins and caps may be from a circle, until `out` has `most` elements.
pub(crate) fn taper(
    subpath: &[PathEl],
    style: &StrokeStyle,
    shares: [f64; 2],
    coarse: &Coarse,
    tolerance: f64,
    (out, most): (&mut BezPath, usize),
) -> f64 {
    let stops = stops(subpath, style.width / 2.0, shares, coarse);
    let legs = stops.windows(2).map(|pair| Leg {
        from: pair[0],
        to: pair[1],
        side: (pair[1].at - pair[0].at).normalize().turn_90(),
    });
    let legs: Vec<Leg> = legs.collect();
    let (Some(first), Some(last)) = (legs.first(), legs.last()) else {
        return 0.0;
    };
    let mut pen = Pen {
        style,
        tolerance,
        out,
        most,
        begun: false,
    };
    pen.side(&legs, true);
    pen.cap(last.to, last.side);
    pen.side(&legs, false);
    pen.cap(first.from, -first.side);
    if pen.begun {
        pen.out.close_path();
    }
    let area = |leg: &Leg| (leg.to.at - leg.from.at).hypot() * (leg.from.half + leg.to.half);
    legs.iter().map(area).sum()
}

fn stops(subpath: &[PathEl], half: f64, [start, end]: [f64; 2], coarse: &Coarse) -> Vec<Stop> {
    let mut places: Vec<(Point, bool)> = Vec::new();
    let mut before: Option<Vec2> = None;
    for segment in segments(subpath.iter().copied()) {
        let Some([first, last]) = directions(&segment) else {
            continue;
        };
        match places.last_mut() {
            None => places.push((segment.start(), false)),
            Some((_, corner)) => *corner = before.is_some_and(|way| way.dot(first) < SMOOTH),
        }
        let pieces = coarse.pieces(&segment);
        let inner = (1..pieces as usize).map(|i| (segment.eval(i as f64 / pieces), false));
        places.extend(inner.chain([(segment.end(), false)]));
        before = Some(last);
    }
    // Where two are at one place there is no way from one to the other.
    places.dedup_by(|next, kept| {
        let same = (next.0 - kept.0).hypot2() < 1e-18;
        kept.1 |= same && next.1;
        same
    });
    let steps = places
        .windows(2)
        .map(|pair| (pair[1].0 - pair[0].0).hypot());
    let length: f64 = steps.clone().sum();
    let mut gone = 0.0;
    let gone = std::iter::once(0.0).chain(steps.map(|step| {
        gone += step;
        gone
    }));
    let places = places.iter().zip(gone);
    let stops = places.map(|(&(at, corner), gone)| Stop {
        at,
        half: half * (start + (end - start) * (gone / length)),
        corner,
    });
    stops.collect()
}

struct Pen<'a> {
    style: &'a StrokeStyle,
    tolerance: f64,
    out: &'a mut BezPath,
    most: usize,
    begun: bool,
}

impl Pen<'_> {
    fn go(&mut self, to: Point) {
        match self.begun {
            true => self.out.line_to(to),
            false => self.out.move_to(to),
        }
        self.begun = true;
    }

    fn all<const N: usize>(&mut self, places: [Point; N]) {
        places.into_iter().for_each(|place| self.go(place));
    }

    /// The outline along one side of `legs`: the first in their direction, the other one back.
    fn side(&mut self, legs: &[Leg], first: bool) {
        let place = |k: usize| if first { k } else { legs.len() - 1 - k };
        // The edge of the leg `k` steps on, in the direction of the outline.
        let edge = |k: usize| {
            let edge = legs[place(k)].edge(first);
            match first {
                true => edge,
                false => edge.reversed(),
            }
        };
        self.go(edge(0).p0);
        for k in 1..legs.len() {
            let stop = match first {
                true => legs[place(k)].from,
                false => legs[place(k)].to,
            };
            self.turn(stop, edge(k - 1), edge(k), first);
        }
        self.go(edge(legs.len() - 1).p1);
    }

    /// From the end of the edge `here` to the beginning of `next`, around `stop`.
    fn turn(&mut self, stop: Stop, here: Line, next: Line, first: bool) {
        let (one, two) = (here.p1 - here.p0, next.p1 - next.p0);
        let (cross, dot) = (one.cross(two), one.dot(two));
        if cross.abs() <= 1e-9 * dot {
            self.go(here.p1);
            return;
        }
        // The outline turns to one side around all that it holds. Where the path goes straight back
        // the outside is on its first side: rounding decides about `cross` there, for each side anew.
        let is_back = cross.abs() <= -1e-9 * dot;
        let is_outer = if is_back { first } else { cross < 0.0 };
        let meet = crossing(here, next);
        if !is_outer {
            match meet.filter(|(_, at)| at.iter().all(|at| (0.0..=1.0).contains(at))) {
                Some((place, _)) => self.go(place),
                // It turns within its width. Through the middle all of it runs the same way round.
                None => self.all([here.p1, stop.at, next.p0]),
            }
            return;
        }
        let join = match stop.corner {
            true => self.style.join,
            false => Join::Round,
        };
        // A miter is as long as its tip is far from the middle, on both sides of that.
        let limit = self.style.miter_limit * stop.half;
        let tip = meet.map(|(place, _)| place);
        let tip = tip.filter(|tip| join == Join::Miter && (*tip - stop.at).hypot() <= limit);
        match (join, tip) {
            (Join::Round, _) => self.arc(stop, here.p1 - stop.at, next.p0 - stop.at),
            (_, Some(tip)) => self.go(tip),
            _ => self.all([here.p1, next.p0]),
        }
    }

    /// Around `stop`, from one place on a circle to another, as [`Vec2`] from there.
    fn arc(&mut self, stop: Stop, from: Vec2, to: Vec2) {
        let angle = from.cross(to).atan2(from.dot(to));
        // Half a turn may have either sign, and no turn too.
        let angle = match angle > 0.0 {
            true if angle > 3.0 => -PI,
            true => 0.0,
            false => angle,
        };
        self.go(stop.at + from);
        // How far a piece may turn before its middle is `tolerance` inside of the circle.
        let most = 2.0 * (1.0 - (self.tolerance / stop.half).min(1.0)).acos();
        let limit = match self.out.elements().len() < self.most {
            true => MOST_PIECES,
            false => LEAST_PIECES,
        };
        let pieces = (-angle / most.max(1e-9)).ceil().min(limit);
        for i in 1..pieces as usize {
            let (sin, cos) = (angle * i as f64 / pieces).sin_cos();
            let way = Vec2::new(from.x * cos - from.y * sin, from.x * sin + from.y * cos);
            self.go(stop.at + way);
        }
        self.go(stop.at + to);
    }

    /// The end at `stop`, from the side `side` of the path to the other one.
    fn cap(&mut self, stop: Stop, side: Vec2) {
        let out = side * stop.half;
        let on = -out.turn_90();
        match self.style.cap {
            _ if stop.half <= 0.0 => {}
            Cap::Butt => {}
            Cap::Square => self.all([stop.at + out + on, stop.at - out + on]),
            Cap::Round => {
                self.arc(stop, out, on);
                self.arc(stop, on, -out);
            }
        }
    }
}

/// Where two lines cross, both endless, and where on each that is, from 0 to 1 between its ends.
fn crossing(a: Line, b: Line) -> Option<(Point, [f64; 2])> {
    let (one, two) = (a.p1 - a.p0, b.p1 - b.p0);
    let cross = one.cross(two);
    if cross.abs() < 1e-12 * one.hypot() * two.hypot() {
        return None;
    }
    let between = b.p0 - a.p0;
    let at = [between.cross(two) / cross, between.cross(one) / cross];
    Some((a.eval(at[0]), at))
}

#[cfg(test)]
#[path = "taper_tests.rs"]
mod tests;
