//! The distances between two nodes: boxes in, lines and labels out. Which edges are measured is
//! decided in scene px, where the numbers come from; where the lines are drawn, in points of the
//! window.
use super::{
    room::Room,
    segment::{Axis, Segment},
};
use egui::{pos2, Pos2, Rect, Vec2};

/// Scene px. Edges as near as this are in one place: computed sizes are off by less.
const SAME: f64 = 0.01;
/// Between a line that is too short for its label and that.
const BESIDE: f32 = 3.0;

/// From an edge of one box to an edge of the other, scene px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    axis: Axis,
    /// Its place on the other axis.
    across: f64,
    from: f64,
    to: f64,
    /// The end of the edge at `to` that does not reach as far as `across`.
    short: Option<f64>,
}

/// `[from, to]` of a box `[x, y, width, height]` along an axis.
fn side(of: [f64; 4], axis: Axis) -> [f64; 2] {
    let [x, y, width, height] = of;
    match axis {
        Axis::X => [x, x + width],
        Axis::Y => [y, y + height],
    }
}

fn middle([from, to]: [f64; 2]) -> f64 {
    (from + to) / 2.0
}

/// What `a` and `b` have in common along an axis; of negative length when they are apart.
fn common(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0].max(b[0]), a[1].min(b[1])]
}

/// The distances from `a` to `b`, those of no length included. Of boxes that overlap, or one in
/// the other, between equal edges; else between the nearest ones, along each axis on which they
/// are apart.
pub fn spans(a: [f64; 4], b: [f64; 4]) -> Vec<Span> {
    let is_in = |inner: [f64; 4], outer: [f64; 4]| {
        [Axis::X, Axis::Y].into_iter().all(|axis| {
            let (inner, outer) = (side(inner, axis), side(outer, axis));
            inner[0] >= outer[0] - SAME && inner[1] <= outer[1] + SAME
        })
    };
    // One ends where the other begins, or before. A side of no length can be inside of the other, and two
    // in one place are not apart.
    let is_apart = |axis: Axis| {
        let (a, b) = (side(a, axis), side(b, axis));
        let is_same = (a[0] - b[0]).abs() <= SAME && (a[1] - b[1]).abs() <= SAME;
        !is_same && (a[1] <= b[0] + SAME || b[1] <= a[0] + SAME)
    };
    let axes = [(Axis::X, Axis::Y), (Axis::Y, Axis::X)];
    let overlap = is_in(a, b) || is_in(b, a) || !(is_apart(Axis::X) || is_apart(Axis::Y));
    if overlap {
        let equal = |(axis, other): (Axis, Axis)| {
            let across = middle(common(side(a, other), side(b, other)));
            let (a, b) = (side(a, axis), side(b, axis));
            [0, 1].map(|end| Span {
                axis,
                across,
                from: a[end],
                to: b[end],
                short: None,
            })
        };
        return axes.into_iter().flat_map(equal).collect();
    }
    let apart = axes.into_iter().filter(|(axis, _)| is_apart(*axis));
    let nearest = apart.map(|(axis, other)| {
        // The boxes face each other as far as both have an edge there, else `b` has none where
        // the line from the middle of `a` ends.
        let (own, its) = (side(a, other), side(b, other));
        let faces = !is_apart(other);
        let across = middle(if faces { common(own, its) } else { own });
        let short = if its[0] > across { its[0] } else { its[1] };
        let (a, b) = (side(a, axis), side(b, axis));
        let is_before = middle(a) <= middle(b);
        Span {
            axis,
            across,
            from: if is_before { a[1] } else { a[0] },
            to: if is_before { b[0] } else { b[1] },
            short: (!faces).then_some(short),
        }
    });
    nearest.collect()
}

impl Span {
    /// Never negative: between two nodes there is no direction that would count as less.
    pub fn length(&self) -> f64 {
        (self.to - self.from).abs()
    }

    /// The line, and the one that prolongs the edge of the other box to its end. `at` has the
    /// place of a point of the scene in the window.
    pub fn lines(&self, at: impl Fn(f64, f64) -> Pos2) -> (Segment, Option<Segment>) {
        let at = |along: f64, across: f64| match self.axis {
            Axis::X => at(along, across),
            Axis::Y => {
                let at = at(across, along);
                pos2(at.y, at.x)
            }
        };
        let (start, end) = (at(self.from, self.across), at(self.to, self.across));
        let line = Segment {
            axis: self.axis,
            across: start.y,
            from: start.x,
            to: end.x,
        };
        let edge = self.short.map(|short| Segment {
            axis: match self.axis {
                Axis::X => Axis::Y,
                Axis::Y => Axis::X,
            },
            across: end.x,
            from: at(self.to, short).y,
            to: end.y,
        });
        (line, edge)
    }
}

/// A label as large as `size` in the middle of what is seen of `line`, or beside a line that is
/// too short for that: under a level one, right of an upright one. It keeps off the frame names,
/// the labels before it and, where it can, the lines. `None` when it cannot, or nothing is seen.
pub fn label(line: &Segment, size: Vec2, room: &Room) -> Option<Rect> {
    let (part, area) = line.longest(size, room)?;
    let own = line.rect(room.pixels_per_point);
    let over = line.over(part, size);
    let beside = || {
        let middle = line.axis.point(part.center(), line.across);
        let corner = match line.axis {
            Axis::X => pos2(middle.x - size.x / 2.0, middle.y + BESIDE),
            Axis::Y => pos2(middle.x + BESIDE, middle.y - size.y / 2.0),
        };
        Rect::from_min_size(corner, size)
    };
    let rect = room.within(area, over.unwrap_or_else(beside));
    let is_over = over.is_some();
    let spares = |place: Rect| {
        let mut lines = room.lines.iter().filter(|line| !(is_over && **line == own));
        !lines.any(|line| line.intersects(place))
    };
    let near = |spares: &dyn Fn(Rect) -> bool| room.nearest(area, rect, own, spares, Vec2::length);
    near(&spares).or_else(|| near(&|_| true))
}

#[cfg(test)]
#[path = "between_tests.rs"]
mod tests;
