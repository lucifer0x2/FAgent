//! Closed subpaths that are smaller than their stroke. The outline of a stroke is the path moved to
//! both sides, one of them the other way round, so that the inside stays open. Where a curve is
//! tighter than half of the width, its inner side has crossed over to the far side. That does no
//! harm where a part of the path is out of reach. But around the places that are near to *all* of a
//! subpath both sides turn in opposite directions and cancel out: a hole in what is a dot.
use kurbo::{
    segments, BezPath, Cap, ParamCurve, PathEl, PathSeg, Point, Rect, Shape, Stroke, Vec2,
};
use std::f64::consts::TAU;

/// Longer ones are left as they are: each place is compared with all of a subpath.
const MOST_ELEMENTS: usize = 64;
/// At which a segment is looked at.
const POINTS: usize = 8;
/// To the edge of the hole, from its middle.
const RAYS: usize = 32;
/// Which places are looked at: on every third way to a corner of the hole, at these shares of it.
const EVERY: usize = 3;
const SHARES: [f64; 6] = [0.05, 0.2, 0.4, 0.6, 0.8, 0.95];

/// For a hole in a scene that has no work left.
const FEW_RAYS: usize = 8;
/// To the middle of a hole, at most.
const STEPS: usize = 30;
/// Lines or points that a place is compared with for one piece of work ([`crate::limits::MAX_WORK`]).
const COMPARED: usize = 64;

/// What `outline`, the `stroke` of `subpath`, leaves open and has to be added to it. Nothing
/// smaller than `least` counts. When no work is `left`, the places that would be open are filled
/// without a look at whether they are: the stroke covers them in any case.
pub(crate) fn hole(
    subpath: &[PathEl],
    stroke: &Stroke,
    outline: &BezPath,
    least: f64,
    left: &mut usize,
) -> Option<BezPath> {
    if !stroke.dash_pattern.is_empty() {
        return None;
    }
    let width = stroke.width;
    let mut ends = subpath.iter().filter_map(PathEl::end_point);
    let (start, last) = (ends.next()?, ends.clone().next_back()?);
    // Other caps where it begins and ends cover the hole.
    let bare = stroke.start_cap == Cap::Butt || stroke.end_cap == Cap::Butt;
    let meets = bare && start.distance(last) <= least;
    let closed = meets || matches!(subpath.last(), Some(PathEl::ClosePath));
    let around = Rect::from_points(start, start);
    let around = ends.fold(around, |around, end| around.union_pt(end));
    let size = around.width().max(around.height());
    // Nearly all subpaths are done here.
    if !closed || size >= width || subpath.len() > MOST_ELEMENTS {
        return None;
    }
    let points: Vec<Point> = segments(subpath.iter().copied())
        .flat_map(|segment| {
            // Of a line the ends are the furthest.
            let count = if let PathSeg::Line(_) = segment {
                1
            } else {
                POINTS
            };
            (0..count).map(move |i| segment.eval(i as f64 / count as f64))
        })
        .collect();
    let rays = if *left > 0 { RAYS } else { FEW_RAYS };
    *left = left.saturating_sub((STEPS + rays) * points.len() / COMPARED);
    let half = width / 2.0;
    let middle = near_to_all(&points, around.center(), half - least)?;
    // The lines between corners cut off a little, so these are a bit further out, but not further
    // than the stroke goes.
    let reach = half + (0.01 * half).min(size * size / (8.0 * half));
    let corners = corners(&points, middle, reach, rays)?;
    // Corners of the path keep places on their inner side filled, sometimes all of them.
    if *left > 0 {
        let mut lines = BezPath::new();
        kurbo::flatten(outline, 0.01 * width, |line| lines.push(line));
        let looks = SHARES.len() * corners.len().div_ceil(EVERY);
        *left = left.saturating_sub(1 + looks * lines.elements().len() / COMPARED);
        let is_open = |share: f64| {
            let mut places = corners
                .iter()
                .step_by(EVERY)
                .map(|c| middle.lerp(*c, share));
            places.any(|place| lines.winding(place) == 0)
        };
        if !SHARES.into_iter().any(is_open) {
            return None;
        }
    }
    // It turns as the outer side of a stroke does.
    let mut hole = BezPath::new();
    hole.move_to(corners[0]);
    corners[1..].iter().for_each(|corner| hole.line_to(*corner));
    hole.close_path();
    Some(hole)
}

/// A place less than `reach` from all `points`, on the way from `start` to the middle of the
/// smallest circle around them.
fn near_to_all(points: &[Point], start: Point, reach: f64) -> Option<Point> {
    let mut place = start;
    for step in 2..2 + STEPS {
        let distance = |point: &&Point| place.distance_squared(**point);
        let furthest = points
            .iter()
            .max_by(|a, b| distance(a).total_cmp(&distance(b)))?;
        if place.distance(*furthest) < reach {
            return Some(place);
        }
        place += (*furthest - place) / step as f64;
    }
    None
}

/// The corners of the places no further than `reach` from any of `points`, around `middle`, which
/// is one of them. Their edge consists of arcs, each with one of the points in its center.
fn corners(points: &[Point], middle: Point, reach: f64, rays: usize) -> Option<Vec<Point>> {
    // Where a ray leaves the first circle, and the center of that.
    let edge = |ray: Vec2| {
        let edges = points.iter().map(|center| {
            let to = *center - middle;
            let beside = ray.cross(to);
            let length = ray.dot(to) + (reach * reach - beside * beside).max(0.0).sqrt();
            (length, *center)
        });
        edges.min_by(|a, b| a.0.total_cmp(&b.0))
    };
    let mut corners = Vec::with_capacity(2 * rays);
    let mut before: Option<(Vec2, Point)> = None;
    for index in 0..=rays {
        let ray = Vec2::from_angle(TAU * index as f64 / rays as f64);
        let (length, center) = edge(ray)?;
        // Between two rays two circles meet.
        if let Some((last, other)) = before.filter(|(_, other)| *other != center) {
            let apart = (center - other) / 2.0;
            let up = (reach * reach - apart.hypot2()).max(0.0).sqrt();
            let up = apart.turn_90().normalize() * up;
            let side = if up.dot(last + ray) < 0.0 { -up } else { up };
            corners.push(other + apart + side);
        }
        corners.push(middle + ray * length);
        before = Some((ray, center));
    }
    // The last ray is the first one.
    corners.pop();
    Some(corners)
}
