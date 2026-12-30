//! Lines around glyphs. The outlines of variable fonts overlap themselves: a stem that crosses a
//! bowl has its own contour, and a line along all of that shows inside the letter. So the line
//! follows the boundary of what the glyph covers.
use vello_common::kurbo::{
    self, BezPath, Join, Line, ParamCurve, ParamCurveCurvature, PathEl, PathSeg, Point, Rect,
    Stroke, StrokeOpts, Vec2,
};

/// Of the size of the em: how far a line may be from where it should be.
const TOLERANCE: f64 = 2e-4;

/// What a line `width` wide covers that runs along the edge of the glyph `path`, in the units of the
/// glyph, `em` of which are the font's size. Corners are mitered up to 4 times the half width
/// ([`REACH`]), as SVG and `-webkit-text-stroke` do it.
pub(crate) fn stroked(path: &BezPath, width: f64, em: f64) -> BezPath {
    let tolerance = em * TOLERANCE;
    let line = boundary(path, tolerance);
    let line = rounded_apart(line.as_ref().unwrap_or(path), width / 2.0, tolerance);
    let style = Stroke::new(width)
        .with_join(Join::Miter)
        .with_miter_limit(REACH);
    let covered = kurbo::stroke(line, &style, &StrokeOpts::default(), tolerance);
    without_waypoints(&covered, tolerance / 10.0)
}

/// `path` without the points on the way of a straight line: a join of two lines that turn by little
/// leaves two of them next to its corner, on what is most of the line around a tight curve.
fn without_waypoints(path: &BezPath, near: f64) -> BezPath {
    let mut out: Vec<PathEl> = Vec::with_capacity(path.elements().len());
    // The two points before the next one, when a line joins them.
    let mut last: Option<(Point, Point)> = None;
    let mut at = Point::ZERO;
    for el in path.elements() {
        let PathEl::LineTo(to) = *el else {
            last = None;
            at = el.end_point().unwrap_or(at);
            out.push(*el);
            continue;
        };
        let from = match last {
            Some((a, b)) if on_the_way(a, b, to, near) => {
                out.pop();
                a
            }
            _ => at,
        };
        out.push(*el);
        last = Some((from, to));
        at = to;
    }
    out.shrink_to_fit();
    BezPath::from_vec(out)
}

fn on_the_way(a: Point, b: Point, c: Point, near: f64) -> bool {
    let (whole, first) = (c - a, b - a);
    first.dot(c - b) >= 0.0 && whole.cross(first).abs() <= near * whole.hypot()
}

/// How far a line may reach out, in halves of its width.
pub(crate) const REACH: f64 = 4.0;

/// `path` with lines for the curves that are tighter than `half`, half the width of the stroke.
/// Beyond the center of such a curve its offset runs backwards, and would take away what the line
/// covers there: the counter of an `o` would stay open where the line fills it.
fn rounded_apart(path: &BezPath, half: f64, tolerance: f64) -> BezPath {
    let tight = |seg: &PathSeg| {
        let curvature = |t: f64| match seg {
            PathSeg::Line(_) => 0.0,
            PathSeg::Quad(q) => q.curvature(t),
            PathSeg::Cubic(c) => c.curvature(t),
        };
        (0..=8).any(|i| {
            let bend = curvature(f64::from(i) / 8.0).abs() * half;
            bend.is_nan() || bend > 0.9
        })
    };
    // A turn by this angle is off by the tolerance on the far side of the line.
    let step = 2.0 * (2.0 * tolerance / (2.0 * half)).sqrt().min(0.5);
    let mut out = BezPath::new();
    let mut at = Point::ZERO;
    for el in path {
        let seg = match el {
            PathEl::QuadTo(a, b) => Some(PathSeg::Quad(kurbo::QuadBez::new(at, a, b))),
            PathEl::CurveTo(a, b, c) => Some(PathSeg::Cubic(kurbo::CubicBez::new(at, a, b, c))),
            _ => None,
        };
        match seg.filter(tight) {
            Some(seg) => {
                let turn = turning(&seg) / step;
                let count = pieces(&seg, tolerance).max(1.5 * turn).ceil().min(64.0) as u32;
                for i in 1..=count {
                    out.line_to(seg.eval(f64::from(i) / f64::from(count)));
                }
            }
            None => out.push(el),
        }
        at = el.end_point().unwrap_or(at);
    }
    out
}

/// By how much the control polygon of a curve turns.
fn turning(seg: &PathSeg) -> f64 {
    let (a, b, c) = match *seg {
        PathSeg::Line(_) => return 0.0,
        PathSeg::Quad(q) => (q.p1 - q.p0, q.p2 - q.p1, Vec2::ZERO),
        PathSeg::Cubic(c) => (c.p1 - c.p0, c.p2 - c.p1, c.p3 - c.p2),
    };
    let between = |a: Vec2, b: Vec2| match a == Vec2::ZERO || b == Vec2::ZERO {
        true => 0.0,
        false => a.cross(b).atan2(a.dot(b)).abs(),
    };
    between(a, b) + between(b, c)
}

/// Into how many lines a curve has to be divided to be off by `tolerance` at the most.
fn pieces(seg: &PathSeg, tolerance: f64) -> f64 {
    let bend =
        |a: Point, b: Point, c: Point| (a.to_vec2() - 2.0 * b.to_vec2() + c.to_vec2()).hypot();
    let most = match *seg {
        PathSeg::Line(_) => return 1.0,
        PathSeg::Quad(q) => 2.0 * bend(q.p0, q.p1, q.p2),
        PathSeg::Cubic(c) => 6.0 * bend(c.p0, c.p1, c.p2).max(bend(c.p1, c.p2, c.p3)),
    };
    (most / (8.0 * tolerance)).sqrt()
}

/// A straight part of a segment.
#[derive(Clone, Copy)]
struct Chord {
    segment: usize,
    /// Of the segment.
    range: (f64, f64),
    line: Line,
    /// Its contour, and its place there.
    contour: usize,
    index: usize,
}

struct Contour {
    segments: Vec<PathSeg>,
    /// Of all chords.
    first: usize,
    count: usize,
}

/// Where contours meet: a chord of a contour, how far along it, and the point.
type Cut = (usize, f64, Point);

/// The part of a contour from one cut to the next.
struct Run {
    segments: Vec<PathSeg>,
    start: Point,
    end: Point,
}

impl Run {
    fn is_twin(&self, other: &Self, near: f64) -> bool {
        let line = |run: &Self| matches!(run.segments[..], [PathSeg::Line(_)]);
        let same = |a: Point, b: Point| (a - b).hypot() <= 8.0 * near;
        line(self) && line(other) && same(self.start, other.start) && same(self.end, other.end)
    }
}

/// The edge of what `path` covers when it is filled (non-zero), or `None` when that is `path`.
fn boundary(path: &BezPath, tolerance: f64) -> Option<BezPath> {
    let (contours, chords) = divided(path, tolerance);
    let size = path.control_box();
    let size = size.width().max(size.height());
    let near = 1e-6 * size;
    let cuts = cuts(&contours, &chords, near);
    let mut whole = Vec::new();
    let mut runs = Vec::new();
    let mut inside = false;
    for (contour, cuts) in contours.iter().zip(&cuts) {
        let own = &chords[contour.first..][..contour.count];
        if cuts.is_empty() {
            let longest = own.iter().map(|chord| chord.line);
            let longest = longest.max_by(|a, b| length(a).total_cmp(&length(b)));
            match longest.is_some_and(|line| is_edge(&chords, line, 1e-4 * size)) {
                true => whole.push(&contour.segments),
                false => inside = true,
            }
            continue;
        }
        for (i, &from) in cuts.iter().enumerate() {
            let to = cuts[(i + 1) % cuts.len()];
            let parts = between(own, from, to);
            let longest = parts.iter().map(|(_, line)| *line);
            let longest = longest.max_by(|a, b| length(a).total_cmp(&length(b)));
            if longest.is_some_and(|line| is_edge(&chords, line, 1e-4 * size)) {
                let run = joined(contour, &parts, from.2, to.2);
                // Where two contours go the same way along each other one is enough.
                if !runs.iter().any(|other| run.is_twin(other, near)) {
                    runs.push(run);
                }
            } else {
                inside = true;
            }
        }
    }
    inside.then(|| {
        let mut out = BezPath::new();
        for segments in whole {
            out.extend(BezPath::from_path_segments(segments.iter().copied()));
            out.close_path();
        }
        chained(runs, 8.0 * near, &mut out);
        out
    })
}

fn length(line: &Line) -> f64 {
    (line.p1 - line.p0).hypot()
}

/// The contours of `path`, all closed, and their chords.
fn divided(path: &BezPath, tolerance: f64) -> (Vec<Contour>, Vec<Chord>) {
    let (mut contours, mut chords) = (Vec::new(), Vec::new());
    let elements = path.elements();
    let starts = (0..elements.len()).filter(|&i| matches!(elements[i], PathEl::MoveTo(_)));
    let starts: Vec<usize> = starts.chain([elements.len()]).collect();
    for range in starts.windows(2) {
        let part = elements[range[0]..range[1]].iter().copied();
        let mut segments: Vec<PathSeg> = kurbo::segments(part).collect();
        let (Some(first), Some(last)) = (segments.first(), segments.last()) else {
            continue;
        };
        let (start, end) = (first.start(), last.end());
        if start != end {
            segments.push(PathSeg::Line(Line::new(end, start)));
        }
        let (contour, first) = (contours.len(), chords.len());
        for (segment, seg) in segments.iter().enumerate() {
            let count = pieces(seg, tolerance).ceil().clamp(1.0, 32.0);
            let mut from = (0.0, seg.start());
            for i in 1..=count as usize {
                let t = i as f64 / count;
                let to = (t, seg.eval(t));
                if from.1 != to.1 {
                    chords.push(Chord {
                        segment,
                        range: (from.0, t),
                        line: Line::new(from.1, to.1),
                        contour,
                        index: chords.len() - first,
                    });
                    from = to;
                }
            }
        }
        contours.push(Contour {
            segments,
            first,
            count: chords.len() - first,
        });
    }
    (contours, chords)
}

/// Per contour where others, or itself, meet it, in order.
fn cuts(contours: &[Contour], chords: &[Chord], near: f64) -> Vec<Vec<Cut>> {
    let mut cuts: Vec<Vec<Cut>> = vec![Vec::new(); contours.len()];
    let boxes: Vec<Rect> = chords
        .iter()
        .map(|chord| Rect::from_points(chord.line.p0, chord.line.p1).inflate(near, near))
        .collect();
    for (i, a) in chords.iter().enumerate() {
        for (j, b) in chords.iter().enumerate().skip(i + 1) {
            let (p, q) = (&boxes[i], &boxes[j]);
            if p.x1 < q.x0 || q.x1 < p.x0 || p.y1 < q.y0 || q.y1 < p.y0 {
                continue;
            }
            let apart = b.index - a.index.min(b.index);
            let last = contours[a.contour].count - 1;
            if a.contour == b.contour && (apart == 1 || (a.index == 0 && b.index == last)) {
                continue;
            }
            for (t, u, at) in meeting(a.line, b.line, near) {
                for (chord, t) in [(a, t), (b, u)] {
                    // The end of a chord is the beginning of the next one.
                    let count = contours[chord.contour].count;
                    let cut = match t >= 1.0 {
                        true => ((chord.index + 1) % count, 0.0, at),
                        false => (chord.index, t, at),
                    };
                    cuts[chord.contour].push(cut);
                }
            }
        }
    }
    for cuts in &mut cuts {
        cuts.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap());
        cuts.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    }
    cuts
}

/// Where `a` and `b` meet, as parts of their lengths. Those of an end are exactly 0 and 1.
fn meeting(a: Line, b: Line, near: f64) -> Vec<(f64, f64, Point)> {
    let (d, e) = (a.p1 - a.p0, b.p1 - b.p0);
    let (long, wide) = (d.hypot(), e.hypot());
    let between = b.p0 - a.p0;
    let cross = d.cross(e);
    let snapped = |t: f64, length: f64| {
        let slack = near / length;
        match t {
            t if t.abs() <= slack => Some(0.0),
            t if (t - 1.0).abs() <= slack => Some(1.0),
            t if (0.0..1.0).contains(&t) => Some(t),
            _ => None,
        }
    };
    if cross.abs() > 1e-9 * long * wide {
        let t = snapped(between.cross(e) / cross, long);
        let u = snapped(between.cross(d) / cross, wide);
        return t
            .zip(u)
            .map(|(t, u)| (t, u, a.eval(t)))
            .into_iter()
            .collect();
    }
    if (between.cross(d) / long).abs() > near {
        return Vec::new();
    }
    // Along each other: where one of them ends on the other.
    let along = |p: Point, line: Line, length: f64| {
        snapped(
            (p - line.p0).dot(line.p1 - line.p0) / (length * length),
            length,
        )
    };
    let of_b = [(0.0, b.p0), (1.0, b.p1)].map(|(u, p)| Some((along(p, a, long)?, u, p)));
    let of_a = [(0.0, a.p0), (1.0, a.p1)].map(|(t, p)| Some((t, along(p, b, wide)?, p)));
    of_b.into_iter().chain(of_a).flatten().collect()
}

/// The parts of a contour's chords from one cut to the next: their parameters, and as lines.
fn between(own: &[Chord], from: Cut, to: Cut) -> Vec<((usize, f64, f64), Line)> {
    let count = own.len();
    // All around when there is but one cut.
    let ahead = (to.0, to.1) > (from.0, from.1);
    let steps = if ahead {
        to.0 - from.0
    } else {
        to.0 + count - from.0
    };
    let parts = (0..=steps).map(|step| {
        let chord = &own[(from.0 + step) % count];
        let start = if step == 0 { from.1 } else { 0.0 };
        let end = if step == steps { to.1 } else { 1.0 };
        let (a, b) = chord.range;
        let part = (chord.segment, a + (b - a) * start, a + (b - a) * end);
        (
            part,
            Line::new(chord.line.eval(start), chord.line.eval(end)),
        )
    });
    parts.filter(|((_, a, b), _)| b > a).collect()
}

/// `parts` as parts of the segments they come from, from exactly `start` to exactly `end`.
fn joined(contour: &Contour, parts: &[((usize, f64, f64), Line)], start: Point, end: Point) -> Run {
    let mut ranges: Vec<(usize, f64, f64)> = Vec::new();
    for &(part, _) in parts {
        match ranges.last_mut() {
            Some(last) if last.0 == part.0 && last.2 == part.1 => last.2 = part.2,
            _ => ranges.push(part),
        }
    }
    let segments = ranges.iter().map(|&(segment, a, b)| {
        let whole = contour.segments[segment];
        match (a, b) == (0.0, 1.0) {
            true => whole,
            false => whole.subsegment(a..b),
        }
    });
    let mut segments: Vec<PathSeg> = segments.collect();
    if let Some(last) = segments.last_mut() {
        match last {
            PathSeg::Line(l) => l.p1 = end,
            PathSeg::Quad(q) => q.p2 = end,
            PathSeg::Cubic(c) => c.p3 = end,
        }
    }
    Run {
        segments,
        start,
        end,
    }
}

/// Whether `line`, a part of a contour, has something on one side only.
fn is_edge(chords: &[Chord], line: Line, away: f64) -> bool {
    let direction = line.p1 - line.p0;
    let aside = Vec2::new(-direction.y, direction.x) * (away / direction.hypot());
    let covered = |p: Point| {
        let around = chords.iter().map(|chord| {
            let Line { p0, p1 } = chord.line;
            if (p0.y <= p.y) == (p1.y <= p.y) {
                return 0;
            }
            let x = p0.x + (p.y - p0.y) / (p1.y - p0.y) * (p1.x - p0.x);
            match (x > p.x, p1.y > p0.y) {
                (false, _) => 0,
                (true, true) => 1,
                (true, false) => -1,
            }
        });
        around.sum::<i32>() != 0
    };
    let middle = line.midpoint();
    covered(middle + aside) != covered(middle - aside)
}

/// Puts `runs` together where one ends and the next begins.
fn chained(mut runs: Vec<Run>, near: f64, out: &mut BezPath) {
    while let Some(first) = runs.pop() {
        out.move_to(first.start);
        let mut end = first.end;
        first.segments.iter().for_each(|s| out.push(s.as_path_el()));
        while (end - first.start).hypot() > near {
            let next = |run: &Run| (run.start - end).hypot() <= near;
            let Some(i) = runs.iter().position(next) else {
                break;
            };
            let run = runs.swap_remove(i);
            run.segments.iter().for_each(|s| out.push(s.as_path_el()));
            end = run.end;
        }
        if (end - first.start).hypot() <= near {
            out.close_path();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vello_common::kurbo::{Circle, Shape};

    fn boxed(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
        Rect::new(x0, y0, x1, y1).to_path(0.1)
    }

    fn all(paths: &[BezPath]) -> BezPath {
        paths.iter().flat_map(|path| path.iter()).collect()
    }

    fn area(path: &BezPath) -> f64 {
        path.area().abs()
    }

    #[test]
    fn what_does_not_overlap_stays_as_it_is() {
        let ring = all(&[
            Circle::new((0.0, 0.0), 50.0).to_path(0.01),
            Circle::new((0.0, 0.0), 30.0)
                .to_path(0.01)
                .reverse_subpaths(),
        ]);
        let apart = all(&[boxed(0.0, 0.0, 10.0, 10.0), boxed(20.0, 0.0, 30.0, 10.0)]);
        // Corners that touch are the edge of both.
        let corner = all(&[boxed(0.0, 0.0, 10.0, 10.0), boxed(10.0, 10.0, 20.0, 20.0)]);
        for path in [ring, apart, corner] {
            assert!(boundary(&path, 0.01).is_none());
        }
    }

    #[test]
    fn only_the_edge_of_overlapping_contours_is_left() {
        // A cross: 12 corners, without the square in the middle.
        let cross = all(&[boxed(0.0, 40.0, 100.0, 60.0), boxed(40.0, 0.0, 60.0, 100.0)]);
        let edge = boundary(&cross, 0.01).unwrap();
        assert!((area(&edge) - 3600.0).abs() < 1e-6);
        assert!((edge.perimeter(0.1) - 400.0).abs() < 1e-6);
        // One around the other, two that share an edge, and one that ends on the edge of another.
        for (paths, expected) in [
            (
                vec![boxed(0.0, 0.0, 50.0, 50.0), boxed(10.0, 10.0, 20.0, 20.0)],
                200.0,
            ),
            (
                vec![boxed(0.0, 0.0, 50.0, 50.0), boxed(50.0, 0.0, 80.0, 50.0)],
                260.0,
            ),
            (
                vec![boxed(0.0, 0.0, 50.0, 50.0), boxed(50.0, 10.0, 80.0, 20.0)],
                260.0,
            ),
            // They share edges of what they cover, which are there once.
            (
                vec![boxed(0.0, 0.0, 50.0, 50.0), boxed(0.0, 0.0, 50.0, 20.0)],
                200.0,
            ),
        ] {
            let edge = boundary(&all(&paths), 0.01).unwrap();
            assert!((edge.perimeter(0.1) - expected).abs() < 1e-6, "{edge:?}");
        }
    }

    #[test]
    fn curves_stay_curves() {
        let bowl = Circle::new((0.0, 0.0), 50.0).to_path(0.01);
        let stem = boxed(40.0, -80.0, 60.0, 80.0);
        // The other way around what they share is not covered, and all of both is an edge.
        let (one, other) = match stem.area().signum() == bowl.area().signum() {
            true => (stem.clone(), stem.reverse_subpaths()),
            false => (stem.reverse_subpaths(), stem.clone()),
        };
        assert!(boundary(&all(&[bowl.clone(), other]), 0.01).is_none());
        let both = all(&[bowl, one]);
        let edge = boundary(&both, 0.01).unwrap();
        let starts = edge.iter().filter(|el| matches!(el, PathEl::MoveTo(_)));
        assert_eq!(starts.count(), 1, "{edge:?}");
        assert!(edge.iter().any(|el| matches!(el, PathEl::CurveTo(..))));
        for (x, y) in (-8..=8).flat_map(|x| (-9..=9).map(move |y| (x, y))) {
            let p = Point::new(f64::from(x) * 7.7, f64::from(y) * 9.9);
            assert_eq!(edge.winding(p) != 0, both.winding(p) != 0, "{p:?}");
        }
    }

    #[test]
    fn a_line_wider_than_a_counter_fills_it() {
        let ring = all(&[
            Circle::new((0.0, 0.0), 50.0).to_path(0.01),
            Circle::new((0.0, 0.0), 30.0)
                .to_path(0.01)
                .reverse_subpaths(),
        ]);
        let line = stroked(&ring, 80.0, 1000.0);
        for x in [0.0, 5.0, 9.0, 20.0, 49.0, 89.0] {
            assert_ne!(line.winding((x, 0.3).into()), 0, "{x}");
        }
        assert_eq!(line.winding((91.0, 0.3).into()), 0);
        // One that leaves some of it.
        let line = stroked(&ring, 40.0, 1000.0);
        assert_eq!(line.winding((9.0, 0.3).into()), 0);
        assert_ne!(line.winding((11.0, 0.3).into()), 0);
    }

    /// Of points that go straight on only the last is left, and a turn back is none of them.
    #[test]
    fn points_on_the_way_are_left_out() {
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        for (x, y) in [(1.0, 0.0), (4.0, 0.0), (9.0, 0.0), (5.0, 0.0), (5.0, 3.0)] {
            path.line_to((x, y));
        }
        path.quad_to((5.0, 9.0), (0.0, 9.0));
        path.line_to((-1.0, 9.0));
        path.line_to((-2.0, 9.0));
        path.close_path();
        let left = without_waypoints(&path, 1e-6);
        assert_eq!(left.to_svg(), "M0,0 L9,0 L5,0 L5,3 Q5,9 0,9 L-2,9 Z");
        assert_eq!(area(&left), area(&path));
    }
}
