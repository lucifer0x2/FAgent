//! The outline against what is known of it from elsewhere: numbers of Figma's own export, the
//! circle, tangents and curvatures, symmetry, and distances measured point by point.
use super::*;
use kurbo::{CubicBez, ParamCurve, ParamCurveCurvature, ParamCurveDeriv, PathEl, PathSeg, Vec2};

const BOX: Rect = Rect::new(0.0, 0.0, 200.0, 160.0);

fn corners(b: Rect, radii: [f64; 4], smoothing: f64) -> Corners {
    Corners::new(b.size(), radii, smoothing)
}

fn cubics(path: &BezPath) -> Vec<CubicBez> {
    let segments = path.segments();
    let cubic = |segment| match segment {
        PathSeg::Cubic(cubic) => Some(cubic),
        _ => None,
    };
    segments.filter_map(cubic).collect()
}

/// Points along the outline, close together.
fn along(path: &BezPath) -> Vec<Point> {
    let points = |segment: PathSeg| (0..64).map(move |i| segment.eval(f64::from(i) / 64.0));
    path.segments().flat_map(points).collect()
}

/// The distance of `point` from a closed run of points.
fn away(point: Point, outline: &[Point]) -> f64 {
    let next = outline.iter().cycle().skip(1);
    let distances = outline.iter().zip(next).map(|(&from, &to)| {
        let side = to - from;
        let t = (point - from).dot(side) / side.hypot2().max(1e-300);
        (point - (from + t.clamp(0.0, 1.0) * side)).hypot()
    });
    distances.fold(f64::INFINITY, f64::min)
}

fn close(a: Point, b: (f64, f64), by: f64) -> bool {
    a.distance(b.into()) < by
}

#[test]
fn a_corner_of_24_at_60_percent_has_the_numbers_of_figmas_export() {
    let path = corners(BOX, [24.0; 4], 0.6).path(BOX);
    let corner = &cubics(&path)[9..];
    // `M0 38.4C0 24.9587 0 18.2381 2.61584 13.1042C4.9168 8.58834 8.58834 4.9168 13.1042
    // 2.61584C18.2381 0 24.9587 0 38.4 0` is what Figma writes for it.
    let expected = [
        [
            (0.0, 38.4),
            (0.0, 24.9587),
            (0.0, 18.2381),
            (2.61584, 13.1042),
        ],
        [
            (2.61584, 13.1042),
            (4.9168, 8.58834),
            (8.58834, 4.9168),
            (13.1042, 2.61584),
        ],
        [
            (13.1042, 2.61584),
            (18.2381, 0.0),
            (24.9587, 0.0),
            (38.4, 0.0),
        ],
    ];
    assert_eq!(corner.len(), 3);
    for (curve, expected) in corner.iter().zip(expected) {
        for (at, expected) in [curve.p0, curve.p1, curve.p2, curve.p3]
            .into_iter()
            .zip(expected)
        {
            assert!(close(at, expected, 1e-4), "{at:?} {expected:?}");
        }
    }
}

#[test]
fn without_smoothing_it_is_the_circle_and_nothing_else() {
    let round = corners(BOX, [30.0, 0.0, 12.0, 80.0], 0.0);
    assert!(!round.is_smooth() && round.reach() == round.largest());
    let path = round.path(BOX);
    assert_eq!(path.elements().len(), 10);
    let center = Point::new(30.0, 30.0);
    for point in along(&path).iter().filter(|p| p.x < 30.0 && p.y < 30.0) {
        assert!(
            (point.distance(center) - 30.0).abs() < 0.0003 * 30.0,
            "{point:?}"
        );
    }
    // A little more than nothing is a little apart, not another shape.
    let barely = along(&corners(BOX, [30.0; 4], 0.002).path(BOX));
    let round = along(&corners(BOX, [30.0; 4], 0.0).path(BOX));
    assert!(barely.iter().all(|p| away(*p, &round) < 0.01));
}

#[test]
fn edge_curve_arc_and_curve_run_into_each_other() {
    for (radius, smoothing) in [(24.0, 0.2), (24.0, 0.6), (60.0, 0.33), (40.0, 0.95)] {
        let path = corners(BOX, [radius; 4], smoothing).path(BOX);
        assert_eq!(path.elements().len(), 18, "{path:?}");
        // The upper right corner: from the upper edge to the right one.
        let [first, arc, last] = cubics(&path)[..3] else {
            panic!("{path:?}");
        };
        let edge = BOX.x1 - (1.0 + smoothing) * radius;
        assert!(close(first.p0, (edge, 0.0), 1e-9), "{first:?}");
        assert!(close(last.p3, (BOX.x1, (1.0 + smoothing) * radius), 1e-9));

        // One tangent on both sides of each joint, the edges' included.
        let direction = |curve: &CubicBez, t: f64| curve.deriv().eval(t).to_vec2().normalize();
        let bend = |a: Vec2, b: Vec2| (a - b).hypot();
        assert!(bend(direction(&first, 0.0), Vec2::new(1.0, 0.0)) < 1e-9);
        assert!(bend(direction(&first, 1.0), direction(&arc, 0.0)) < 1e-9);
        assert!(bend(direction(&arc, 1.0), direction(&last, 0.0)) < 1e-9);
        assert!(bend(direction(&last, 1.0), Vec2::new(0.0, 1.0)) < 1e-9);

        // It leaves the edge without curvature. At the arc Figma's curve bends more than the arc,
        // up to 1.6 times as much: only the tangent is continuous there.
        assert!(first.curvature(0.0).abs() < 1e-9 && last.curvature(1.0).abs() < 1e-9);
        let times = first.curvature(1.0).abs() * radius;
        assert!((1.25..1.6).contains(&times), "{times}");
        assert!((arc.curvature(0.5).abs() * radius - 1.0).abs() < 0.01);

        // The arc is on the circle, and 90° × (1 - smoothing) of it.
        let center = Point::new(BOX.x1 - radius, radius);
        for i in 0..=16 {
            let at = arc.eval(f64::from(i) / 16.0);
            assert!(
                (at.distance(center) - radius).abs() < 3e-4 * radius,
                "{at:?}"
            );
        }
        let turn = (arc.p3 - center).atan2() - (arc.p0 - center).atan2();
        assert!((turn.to_degrees() - 90.0 * (1.0 - smoothing)).abs() < 1e-6);
    }
}

#[test]
fn fully_smoothed_corners_have_no_arc_left() {
    let path = corners(BOX, [30.0; 4], 1.0).path(BOX);
    let curves = cubics(&path);
    assert_eq!(curves.len(), 8, "{path:?}");
    // The two curves of a corner meet on its diagonal, where the circle is.
    let middle = 30.0 * (1.0 - std::f64::consts::FRAC_1_SQRT_2);
    assert!(close(curves[0].p3, (BOX.x1 - middle, middle), 1e-9));
    assert_eq!(curves[0].p0.x, BOX.x1 - 60.0);
}

#[test]
fn corners_are_symmetrical_and_alike() {
    let path = corners(BOX, [35.0; 4], 0.7).path(BOX);
    let outline = along(&path);
    for p in &outline {
        for q in [(200.0 - p.x, p.y), (p.x, 160.0 - p.y)] {
            assert!(away(q.into(), &outline) < 1e-9, "{p:?}");
        }
    }
    // About the diagonal of a corner.
    for p in outline.iter().filter(|p| p.x < 60.0 && p.y < 60.0) {
        assert!(away((p.y, p.x).into(), &outline) < 1e-9, "{p:?}");
    }
    // A turned box has the same corners in other places.
    let turned = |[a, b, c, d]: [f64; 4]| [d, a, b, c];
    let radii = [60.0, 10.0, 30.0, 45.0];
    let tall = Rect::new(0.0, 0.0, 160.0, 200.0);
    let before = corners(BOX, radii, 1.0).smoothing();
    let after = corners(tall, turned(radii), 1.0).smoothing();
    for (a, b) in turned(before).into_iter().zip(after) {
        assert!((a - b).abs() < 1e-9, "{before:?} {after:?}");
    }
}

/// `web/tests/corner-shape.test.ts` has the same table for the preview.
#[test]
fn smoothing_gives_way_where_an_edge_is_short_and_the_radius_does_not() {
    /// Size, radii, smoothing, and what is left of it at each corner.
    type Case = ([f64; 2], [f64; 4], f64, [f64; 4]);
    let cases: [Case; 9] = [
        ([200.0, 100.0], [20.0; 4], 0.6, [0.6; 4]),
        // 100 / (2 × 40) - 1 is left on the upright edges.
        ([200.0, 100.0], [40.0; 4], 0.6, [0.25; 4]),
        // Pills keep their half circles, also from a radius that is far too large.
        ([200.0, 40.0], [20.0; 4], 1.0, [0.0; 4]),
        ([200.0, 40.0], [999.0; 4], 1.0, [0.0; 4]),
        ([48.0, 48.0], [24.0; 4], 0.6, [0.0; 4]),
        // Each corner for itself.
        (
            [200.0, 100.0],
            [40.0, 40.0, 0.0, 0.0],
            1.0,
            [1.0, 1.0, 0.0, 0.0],
        ),
        (
            [200.0, 100.0],
            [40.0, 10.0, 10.0, 40.0],
            1.0,
            [0.25, 1.0, 1.0, 0.25],
        ),
        // The left edge leaves the first corner nothing, so the second one gets all of the rest.
        (
            [100.0, 80.0],
            [40.0, 40.0, 0.0, 40.0],
            1.0,
            [0.0, 0.5, 0.0, 0.0],
        ),
        (
            [100.0, 82.5],
            [50.0, 30.0, 25.0, 10.0],
            1.0,
            [0.25, 0.25, 0.8, 1.0],
        ),
    ];
    for ([width, height], radii, smoothing, expected) in cases {
        let b = Rect::new(0.0, 0.0, width, height);
        let found = corners(b, radii, smoothing);
        for (found, expected) in found.smoothing().into_iter().zip(expected) {
            assert!(
                (found - expected).abs() < 1e-9,
                "{radii:?}: {found} {expected}"
            );
        }
        assert_eq!(found.radii(), corners(b, radii, 0.0).radii(), "{radii:?}");
        assert_eq!(found.is_smooth(), expected.iter().any(|s| *s > 0.0));
        // No edge is run along backwards, or for nothing.
        let path = found.path(b);
        assert_eq!(path.elements().last(), Some(&PathEl::ClosePath));
        for segment in path.segments().filter(|_| found.is_smooth()) {
            if let PathSeg::Line(line) = segment {
                let inward = b.center() - line.p0;
                assert!(
                    (line.p1 - line.p0).cross(inward) > 1e-3,
                    "{radii:?}: {line:?}"
                );
            }
        }
    }
}

/// An outline `by` px further out, or in when negative, as strokes and shadows make it.
fn offset(of: &Corners, by: f64) -> Corners {
    of.with_radii(of.radii().map(|r| r.map(|r| (r + by).max(0.0))))
}

#[test]
fn an_outline_at_a_distance_keeps_that_distance() {
    // Smoothing, distance as a part of the radius, and how far from it a point may be.
    let cases = [
        (0.0, 0.5, 0.0002),
        (0.6, 0.1, 0.0002),
        (0.6, 1.0, 0.0034),
        (0.6, -0.1, 0.0001),
        (0.6, -0.5, 0.0013),
        (0.6, -0.95, 0.0098),
        (1.0, 0.1, 0.0007),
        (1.0, 1.0, 0.012),
        (1.0, -0.1, 0.0004),
        (1.0, -0.5, 0.0027),
        (1.0, -0.95, 0.0251),
    ];
    let radius = 40.0;
    for (smoothing, part, most) in cases {
        let by = part * radius;
        let base = corners(BOX, [radius; 4], smoothing);
        let there = offset(&base, by).path(BOX.inflate(by, by));
        let outline = along(&base.path(BOX));
        let off = along(&there)
            .into_iter()
            .map(|p| (away(p, &outline) - by.abs()).abs());
        let off = off.fold(0.0, f64::max) / radius;
        assert!(off < most, "{smoothing} {part}: {off}");
    }
}

/// The inner outline of a border that is wider than the radius on one side only.
#[test]
fn a_corner_with_a_radius_on_one_side_only_is_square() {
    let base = corners(BOX, [16.0; 4], 0.6);
    let inner = Rect::new(4.0, 4.0, 180.0, 156.0);
    let flat = |r: [f64; 2]| r.map(|r| (r - 4.0).max(0.0));
    for [x, y] in [[20.0, 4.0], [4.0, 20.0]] {
        for narrow in 1..16_u32 {
            // `narrow` says which corners have the wide side.
            let radii = std::array::from_fn(|i| match narrow >> i & 1 {
                1 => flat([20.0 - x, 20.0 - y]),
                _ => flat([16.0; 2]),
            });
            let path = base.with_radii(radii).path(inner);
            for segment in path.segments() {
                if let PathSeg::Line(line) = segment {
                    let along = line.p1 - line.p0;
                    let straight = along.x.abs().min(along.y.abs()) < 1e-9;
                    assert!(straight, "{radii:?}: {line:?}");
                }
            }
            // Nothing is cut off a square corner, and little of the others.
            let missing = inner.area() - kurbo::Shape::area(&path);
            let square = f64::from(narrow.count_ones());
            let most = (4.0 - square) * 12.0 * 12.0 * 0.25;
            assert!((-1e-6..=most).contains(&missing), "{radii:?}: {missing}");
        }
    }
}

#[test]
fn an_outline_without_room_for_it_gives_way_too() {
    // The inner edge of a wide ring: the square corner beside it does not get smaller.
    let base = corners(Rect::new(0.0, 0.0, 80.0, 200.0), [40.0, 0.0, 0.0, 0.0], 1.0);
    assert_eq!(base.smoothing()[0], 1.0);
    let inner = Rect::new(10.0, 10.0, 70.0, 190.0);
    let fitted = offset(&base, -10.0).reduced(inner.size());
    assert!((fitted.reach() - 60.0).abs() < 1e-9, "{fitted:?}");
    assert_eq!(fitted.radii()[0], [30.0; 2]);
    assert!((fitted.smoothing()[0] - 0.75).abs() < 1e-9);
    // Radii that overlap on their own leave no smoothing.
    let tight = base.reduced(Size::new(20.0, 200.0));
    assert_eq!((tight.radii()[0], tight.is_smooth()), ([20.0; 2], false));
    // And what has room stays as it is.
    assert_eq!(base.reduced(Size::new(80.0, 200.0)), base);
}

#[test]
fn it_is_never_further_from_the_circle_than_it_says() {
    for smoothing in [0.1, 0.3, 0.6, 0.8, 1.0] {
        let shape = corners(BOX, [40.0; 4], smoothing);
        let round = along(&corners(BOX, [40.0; 4], 0.0).path(BOX));
        let off = along(&shape.path(BOX)).into_iter().map(|p| away(p, &round));
        let (off, most) = (off.fold(0.0, f64::max), shape.from_round());
        // The circle itself is drawn 0.0003 of its radius off.
        assert!(off <= most + 0.012, "{smoothing}: {off} {most}");
        assert!(off > 0.8 * most, "{smoothing}: {off} {most}");
    }
}

#[test]
fn a_blur_of_round_corners_is_no_further_off_than_it_says() {
    let radius = 40.0;
    for smoothing in [0.3, 0.6, 1.0] {
        let shape = corners(BOX, [radius; 4], smoothing);
        let (smooth, round) = (shape.path(BOX), corners(BOX, [radius; 4], 0.0).path(BOX));
        // The cells beside one edge of a corner that only the round one covers. They are much thinner
        // than a pixel.
        const CELL: [f64; 2] = [0.5, 0.04];
        let at = |x: i32, y: i32| {
            Point::new(
                (f64::from(x) + 0.5) * CELL[0],
                (f64::from(y) + 0.5) * CELL[1],
            )
        };
        let cells = (0..300).flat_map(|y| (0..160).map(move |x| at(x, y)));
        let only =
            |p: &Point| kurbo::Shape::contains(&round, *p) && !kurbo::Shape::contains(&smooth, *p);
        let sliver = cells.filter(only);
        let sliver: Vec<Point> = sliver.flat_map(|p| [p, Point::new(p.y, p.x)]).collect();
        for sigma in [4.0, 8.0, 16.0, 40.0] {
            let blurred = |at: Point| {
                let part = |p: &Point| (-(*p - at).hypot2() / (2.0 * sigma * sigma)).exp();
                let sum = sliver.iter().map(part).sum::<f64>() * CELL[0] * CELL[1];
                sum / (std::f64::consts::TAU * sigma * sigma)
            };
            let points = (-5..20).flat_map(|y| (-5..20).map(move |x| (x, y)));
            let points = points.map(|(x, y)| Point::new(f64::from(x) * 3.0, f64::from(y) * 3.0));
            let off = points.clone().map(blurred).fold(0.0, f64::max);
            let most = shape.from_round_blurred(sigma);
            assert!(off <= most, "{smoothing} {sigma}: {off} {most}");
            assert!(off > 0.3 * most, "{smoothing} {sigma}: {off} {most}");

            // As one bell for each sliver.
            let one = shape.sliver().unwrap();
            let long = (sigma * sigma + one.variance).sqrt();
            let bell = |x: f64, y: f64| {
                let (x, y) = ((x - one.along) / long, (y - one.inside) / sigma);
                (-(x * x + y * y) / 2.0).exp()
            };
            let strength = one.area / (std::f64::consts::TAU * long * sigma);
            let left = |p: Point| (blurred(p) - strength * (bell(p.x, p.y) + bell(p.y, p.x))).abs();
            let left = points.map(left).fold(0.0, f64::max);
            let most = shape.from_slivers_blurred(sigma);
            assert!(
                left <= most + 2e-4,
                "{smoothing} {sigma}: {left} {most} of {off}"
            );
        }
    }
}

#[test]
fn a_round_box_of_its_reach_lies_within_it() {
    for smoothing in [0.1, 0.35, 0.6, 1.0] {
        let shape = corners(BOX, [40.0; 4], smoothing);
        let reach = shape.reach();
        assert!((reach - 40.0 * (1.0 + smoothing)).abs() < 1e-9);
        let inner = along(&corners(BOX, [reach; 4], 0.0).path(BOX));
        let outer = shape.path(BOX);
        let middle = BOX.center();
        for p in &inner {
            let within = p.lerp(middle, 1e-3);
            assert!(kurbo::Shape::contains(&outer, within), "{smoothing} {p:?}");
        }
    }
}
