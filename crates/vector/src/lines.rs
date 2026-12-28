//! Curves as lines. Vello flattens curves to 0.25 px, which shows on something as small as an
//! icon, and loses shapes with a cubic that is almost straight. Lines it draws as they are, and
//! their number is what they cost: every one of them is another entry in each tile it touches.
//!
//! So a line goes as far as it stays close to the path, over as many curves as that takes: the
//! outline of a stroke has far more curves than lines are needed on screen. Then the points between
//! are moved to where the lines enclose as much as the path does, since chords alone would make
//! every round shape a little smaller.
use crate::outline::{points, subpaths};
use kurbo::{BezPath, ParamCurve, PathEl, PathSeg, Point, Vec2};

/// Of one curve while it is followed. Only curves over many thousands of pixels would get more.
const MOST_PIECES: f64 = 1024.0;

/// How much closer the path is followed than its lines have to be.
const FINER: f64 = 8.0;

/// `path` as lines that are about `tolerance` away from it at most.
pub fn flatten(path: &BezPath, tolerance: f64) -> BezPath {
    // Also for one that makes no sense.
    let tolerance = tolerance.max(1e-12);
    let mut out = BezPath::new();
    for subpath in subpaths(path) {
        let closed = matches!(subpath.last(), Some(PathEl::ClosePath));
        let trace = trace(subpath, tolerance / FINER);
        let kept = far_reaching(&trace, tolerance);
        let lines = balanced(&trace, &kept, tolerance);
        let mut lines = lines.into_iter();
        if let Some(start) = lines.next() {
            out.move_to(start);
        }
        lines.for_each(|point| out.line_to(point));
        if closed {
            out.close_path();
        }
    }
    let mut elements = out.into_elements();
    elements.shrink_to_fit();
    BezPath::from_vec(elements)
}

/// The points of a subpath, close together on curves. It ends where it began: that is what a fill
/// does with an open one.
fn trace(subpath: &[PathEl], tolerance: f64) -> Vec<Point> {
    let mut trace: Vec<Point> = Vec::with_capacity(4 * subpath.len());
    let mut at = Point::ZERO;
    for element in subpath {
        let curve = match *element {
            PathEl::QuadTo(a, b) => Some(PathSeg::Quad(kurbo::QuadBez::new(at, a, b))),
            PathEl::CurveTo(a, b, c) => Some(PathSeg::Cubic(kurbo::CubicBez::new(at, a, b, c))),
            _ => None,
        };
        if let Some(curve) = curve {
            let count = pieces(&curve, tolerance);
            trace.extend((1..count).map(|i| curve.eval(i as f64 / count as f64)));
        }
        if let Some(end) = points(element).last() {
            trace.push(end);
            at = end;
        }
    }
    if let (Some(&start), Some(&end)) = (trace.first(), trace.last()) {
        if start != end {
            trace.push(start);
        }
    }
    trace
}

/// Into how many pieces of equal parameter length a curve is cut. The distance of a chord from its
/// piece is at most an eighth of the largest second derivative times the length squared (Wang's
/// formula). It has no case of its own for curves that are straight or turn back.
fn pieces(curve: &PathSeg, tolerance: f64) -> usize {
    let bend = |a: Point, b: Point, c: Point| ((a - b) + (c - b)).hypot();
    let pieces = match curve {
        PathSeg::Line(_) => 1.0,
        PathSeg::Quad(q) => (bend(q.p0, q.p1, q.p2) / (4.0 * tolerance)).sqrt(),
        PathSeg::Cubic(c) => {
            let most = bend(c.p0, c.p1, c.p2).max(bend(c.p1, c.p2, c.p3));
            (0.75 * most / tolerance).sqrt()
        }
    };
    // Also for a number that is none.
    pieces.ceil().clamp(1.0, MOST_PIECES) as usize
}

/// The points of `trace` to draw lines between: from each one the furthest that a line reaches
/// without leaving what is between them by more than `tolerance`.
fn far_reaching(trace: &[Point], tolerance: f64) -> Vec<usize> {
    let mut kept = vec![0];
    let mut from = 0;
    while from + 1 < trace.len() {
        let mut next = from + 1;
        let mut view = View::default();
        // How far away the path has been. It must not come back: a line would leave out the tip.
        let mut far = 0.0_f64;
        for (index, point) in trace.iter().enumerate().skip(from + 1) {
            let step = *point - trace[from];
            let distance = step.hypot2().sqrt();
            if distance < far - tolerance || !view.sees(step) {
                break;
            }
            next = index;
            far = far.max(distance);
            if distance > tolerance {
                view.narrow(step, tolerance / distance);
            }
        }
        kept.push(next);
        from = next;
    }
    kept
}

/// The directions in which a line passes everything it has to.
#[derive(Default)]
struct View {
    /// Their sides, right and left; `None` while there is no limit.
    sides: Option<[Vec2; 2]>,
}

impl View {
    fn sees(&self, step: Vec2) -> bool {
        let within = |[right, left]: [Vec2; 2]| right.cross(step) >= 0.0 && step.cross(left) >= 0.0;
        self.sides.is_none_or(within)
    }

    /// To what passes the end of `step`, which it sees, at the angle with this sine at most.
    fn narrow(&mut self, step: Vec2, sine: f64) {
        let along = (1.0 - sine * sine).max(0.0).sqrt();
        let right = Vec2::new(
            step.x * along + step.y * sine,
            step.y * along - step.x * sine,
        );
        let left = Vec2::new(
            step.x * along - step.y * sine,
            step.y * along + step.x * sine,
        );
        self.sides = Some(match self.sides {
            None => [right, left],
            Some([old_right, old_left]) => [
                if old_right.cross(right) > 0.0 {
                    right
                } else {
                    old_right
                },
                if left.cross(old_left) > 0.0 {
                    left
                } else {
                    old_left
                },
            ],
        });
    }
}

/// The points `kept` of `trace`, moved so that each line has as much of the path on one side as on
/// the other. Corners stay where they are, and no point goes further than an arc between two of them
/// asks for.
fn balanced(trace: &[Point], kept: &[usize], tolerance: f64) -> Vec<Point> {
    let furthest = 4.0 / 3.0 * tolerance;
    let count = kept.len().saturating_sub(1);
    if count < 2 {
        return kept.iter().map(|&at| trace[at]).collect();
    }
    let corner: Vec<bool> = (0..count).map(|i| is_corner(trace, kept[i])).collect();
    // How far each line has to move to its side.
    let moves: Vec<Vec2> = kept
        .windows(2)
        .map(|ends| bulge(&trace[ends[0]..=ends[1]]))
        .collect();
    // A line with one end at a corner turns around it instead, so its other end goes twice as far.
    let wants = |line: usize, other_end: usize| match corner[other_end % count] {
        true => 2.0 * moves[line],
        false => moves[line],
    };
    let mut out: Vec<Point> = (0..count)
        .map(|i| {
            let before = (i + count - 1) % count;
            let shift = match corner[i] {
                true => Vec2::ZERO,
                false => 0.5 * (wants(before, before) + wants(i, i + 1)),
            };
            trace[kept[i]] + shift * (furthest / shift.hypot()).min(1.0)
        })
        .collect();
    out.push(out[0]);
    out
}

/// The way from the line between the ends of `trace` to the line beside it that has as much of
/// `trace` on one side as on the other.
fn bulge(trace: &[Point]) -> Vec2 {
    let (start, end) = (trace[0], trace[trace.len() - 1]);
    let along = end - start;
    let length = along.hypot2();
    if trace.len() < 3 || length <= 0.0 {
        return Vec2::ZERO;
    }
    let pairs = trace.windows(2);
    let twice: f64 = pairs.map(|p| (p[0] - start).cross(p[1] - start)).sum();
    // The area over the length of the line, at right angles to it.
    Vec2::new(along.y, -along.x) * (0.5 * twice / length)
}

/// Whether the closed `trace` turns by more than 30 degrees at one point. A curve that is followed
/// closely does not.
fn is_corner(trace: &[Point], at: usize) -> bool {
    let last = trace.len() - 1;
    let before = trace[at] - trace[if at == 0 { last - 1 } else { at - 1 }];
    let after = trace[at + 1] - trace[at];
    before.dot(after) < 0.866 * before.hypot() * after.hypot()
}

#[cfg(test)]
#[path = "lines_tests.rs"]
mod tests;
