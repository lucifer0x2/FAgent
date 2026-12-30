//! Tapered strokes against places on both sides of the path, found without them.
use crate::limits::{MAX_SCENE_WORK, MAX_WORK};
use crate::tests::{icons, lines, Random};
use crate::{scan, Budget, Outline, StrokeStyle, ViewBox};
use kurbo::{
    BezPath, Cap, Join, ParamCurve, ParamCurveArclen, ParamCurveDeriv, Point, Shape, Vec2,
};

const LINE: StrokeStyle = StrokeStyle {
    width: 4.0,
    cap: Cap::Butt,
    join: Join::Round,
    miter_limit: 4.0,
    dash: None,
};

fn path(d: &str) -> BezPath {
    scan(d).unwrap().outline
}

fn taper(d: &str, style: StrokeStyle, shares: [f64; 2]) -> Outline {
    let budget = &mut Budget::default();
    Outline::tapered_within(&path(d), &style, shares, &ViewBox::DEFAULT, budget)
}

fn bounds(outline: &Outline) -> [f64; 4] {
    let ink = outline.ink.unwrap();
    [ink.x0, ink.y0, ink.x1, ink.y1].map(|v| (v * 1000.0).round() / 1000.0)
}

/// Places along `path`, with the direction across it and half the width there.
fn walk(path: &BezPath, width: f64, [start, end]: [f64; 2]) -> Vec<(Point, Vec2, f64)> {
    let length: f64 = path.segments().map(|s| s.arclen(1e-6)).sum();
    let (mut before, mut all) = (0.0, Vec::new());
    for segment in path.segments() {
        let slope = segment.to_cubic().deriv();
        for i in 0..=400 {
            let t = i as f64 / 400.0;
            let gone = before + segment.subsegment(0.0..t).arclen(1e-6);
            let half = width / 2.0 * (start + (end - start) * gone / length);
            let way = slope.eval(t).to_vec2();
            if way.hypot() > 1e-9 {
                all.push((segment.eval(t), way.normalize().turn_90(), half));
            }
        }
        before += segment.arclen(1e-6);
    }
    all
}

#[test]
fn a_line_becomes_a_wedge_with_the_caps_of_each_end() {
    let wedge = taper("M2 12h20", LINE, [1.0, 0.0]);
    assert_eq!(bounds(&wedge), [2.0, 10.0, 22.0, 14.0]);
    assert!((wedge.area - 40.0).abs() < 1e-9);
    let covers = |outline: &Outline, x, y| lines(&outline.path).winding(Point::new(x, y)) != 0;
    // Half way it is half as wide.
    assert!(covers(&wedge, 12.0, 12.9) && !covers(&wedge, 12.0, 13.1));
    let round = StrokeStyle {
        cap: Cap::Round,
        ..LINE
    };
    assert_eq!(
        bounds(&taper("M2 12h20", round, [1.0, 0.5])),
        [0.0, 10.0, 23.0, 14.0]
    );
    let square = StrokeStyle {
        cap: Cap::Square,
        ..LINE
    };
    assert_eq!(
        bounds(&taper("M2 12h20", square, [0.0, 1.0])),
        [2.0, 10.0, 24.0, 14.0]
    );
    // Each subpath begins anew, and one without a length is a dot.
    let two = taper("M2 6h20M2 18h20", LINE, [1.0, 0.0]);
    assert_eq!(bounds(&two), [2.0, 4.0, 22.0, 20.0]);
    assert_eq!(
        bounds(&taper("M12 12h0", round, [0.5, 1.0])),
        [11.0, 11.0, 13.0, 13.0]
    );
    let none = taper("M12 12h0", round, [0.0, 1.0]);
    assert!(none.ink.is_none(), "{:?}", none.path);
}

#[test]
fn the_same_share_at_both_ends_is_a_stroke_of_that_width() {
    let style = StrokeStyle { width: 2.0, ..LINE };
    let budget = &mut Budget::default();
    let half = Outline::stroke_within(&path("M2 2h20v20z"), &style, &ViewBox::DEFAULT, budget);
    assert_eq!(taper("M2 2h20v20z", LINE, [0.5, 0.5]).path, half.path);
}

#[test]
fn corners_have_the_join_of_the_stroke() {
    // The corner at 12, 4, where the line is 3 wide.
    let corner = |join, miter_limit| {
        let style = StrokeStyle {
            join,
            miter_limit,
            ..LINE
        };
        let outline = taper("M12 20V4H28", style, [1.0, 0.5]);
        let reach = |x: f64, y: f64| {
            let line = lines(&outline.path);
            let along = |i: usize| i as f64 * 0.01;
            let is_in = |i: &usize| {
                line.winding(Point::new(12.0 - x * along(*i), 4.0 - y * along(*i))) != 0
            };
            along((0..400).take_while(is_in).count())
        };
        reach(1.0, 1.0)
    };
    assert!((corner(Join::Miter, 4.0) - 1.5).abs() < 0.08);
    assert!((corner(Join::Round, 4.0) - 1.5 / 2.0_f64.sqrt()).abs() < 0.08);
    assert!((corner(Join::Bevel, 4.0) - 0.75).abs() < 0.08);
    assert!((corner(Join::Miter, 1.2) - 0.75).abs() < 0.08);
}

/// Where a path goes straight back, what is left of the turn to either side comes from rounding.
#[test]
fn a_line_there_and_back_has_a_tip() {
    let mut random = Random::new(2);
    for shares in [[1.0, 0.6], [0.0, 1.0], [0.3, 0.9]] {
        for _ in 0..400 {
            let mut place = || (random.between(2.0, 22.0) * 100.0).round() / 100.0;
            let (from, to) = (Point::new(place(), place()), Point::new(place(), place()));
            let [x, y, a, b] = [from.x, from.y, to.x, to.y];
            let d = format!("M{x} {y}L{a} {b}L{x} {y}");
            let outline = taper(&d, LINE, shares);
            let half = LINE.width / 2.0 * (shares[0] + shares[1]) / 2.0;
            let way = (to - from).normalize();
            for turn in [-1.4, 0.0, 1.4_f64] {
                let out = Vec2::new(
                    way.x * turn.cos() - way.y * turn.sin(),
                    way.x * turn.sin() + way.y * turn.cos(),
                );
                let place = to + out * (0.95 * half);
                assert_ne!(lines(&outline.path).winding(place), 0, "{d} {shares:?}");
            }
        }
    }
}

#[test]
fn it_covers_what_lies_across_the_path_and_nothing_else() {
    let mut random = Random::new(9);
    let style = StrokeStyle {
        width: 3.0,
        cap: Cap::Round,
        ..LINE
    };
    let mut checked = [0; 2];
    let mut check = |d: &str, shares: [f64; 2]| {
        let budget = &mut Budget::default();
        let path = path(d);
        let outline = Outline::tapered_within(&path, &style, shares, &ViewBox::DEFAULT, budget);
        let drawn = lines(&outline.path);
        let subpaths: Vec<BezPath> = crate::outline::subpaths(&path)
            .map(|subpath| BezPath::from_vec(subpath.to_vec()))
            .collect();
        let ways: Vec<_> = subpaths
            .iter()
            .flat_map(|s| walk(s, style.width, shares))
            .collect();
        for (at, across, half) in ways.iter().step_by(23) {
            for share in [-0.9, -0.4, 0.4, 0.9] {
                let place = *at + *across * (half * share);
                if half * (1.0 - share.abs()) > 0.02 {
                    assert_ne!(
                        drawn.winding(place),
                        0,
                        "{d} {shares:?}: {place:?} at {at:?}"
                    );
                    checked[0] += 1;
                }
            }
        }
        for _ in 0..60 {
            let place = Point::new(random.between(-3.0, 27.0), random.between(-3.0, 27.0));
            let out = ways
                .iter()
                .map(|(at, _, half)| (place - *at).hypot() - half);
            if out.fold(f64::INFINITY, f64::min) > 0.05 {
                assert_eq!(drawn.winding(place), 0, "{d} {shares:?}: {place:?}");
                checked[1] += 1;
            }
        }
    };
    for (_, parts) in icons() {
        for d in parts.iter().filter(|d| d.len() < 400) {
            check(d, [1.0, 0.0]);
            check(d, [0.2, 0.9]);
        }
    }
    let mut random = Random::new(4);
    for _ in 0..60 {
        let mut place = || {
            format!(
                "{:.2} {:.2}",
                random.between(2.0, 22.0),
                random.between(2.0, 22.0)
            )
        };
        let (a, b, c, d) = (place(), place(), place(), place());
        check(&format!("M{a}L{b}L{c}C{d} {a} {b}"), [0.0, 1.0]);
        check(&format!("M{a}Q{b} {c}L{d}z"), [1.0, 0.3]);
    }
    assert!(checked.iter().all(|checked| *checked > 3000), "{checked:?}");
}

#[test]
fn awkward_paths_stay_within_their_limits() {
    let style = StrokeStyle {
        cap: Cap::Round,
        width: 100_000.0,
        ..LINE
    };
    let straight_back = "M2 12h20h-20";
    let hooks: String = (0..800).map(|i| format!("C{i} 0 9 {i} 9 9")).collect();
    let hooks = format!("M0 0{hooks}");
    let far = "M-1e5-1e5L1e5 1e5L-1e5 1e5C1e5 1e5-1e5-1e5 1e-9 0";
    for d in [
        straight_back,
        "M0 0L1e-9 0",
        far,
        &hooks,
        "M1 1z",
        "M1 1h5z",
    ] {
        for join in [Join::Miter, Join::Round, Join::Bevel] {
            for width in [1e-6, 1.0, 1e5] {
                let style = StrokeStyle {
                    join,
                    width,
                    ..style
                };
                let mut budget = Budget::default();
                let outline = Outline::tapered_within(
                    &path(d),
                    &style,
                    [0.0, 1.0],
                    &ViewBox::DEFAULT,
                    &mut budget,
                );
                let elements = outline.path.elements();
                let points = || elements.iter().flat_map(crate::outline::points);
                assert!(
                    points().all(|p| p.is_finite() && p.to_vec2().hypot() < 1e6),
                    "{d:.20}"
                );
                assert!(elements.len() < 3 * MAX_WORK, "{d:.20}: {}", elements.len());
                assert!(MAX_SCENE_WORK - budget.work <= MAX_WORK);
            }
        }
    }
    // The last of many is drawn all the same.
    let mut budget = Budget {
        work: 0,
        ..Budget::default()
    };
    let last = Outline::tapered_within(
        &path("M4 20C4 4 20 4 20 20"),
        &LINE,
        [1.0, 0.2],
        &ViewBox::DEFAULT,
        &mut budget,
    );
    assert!(last.area > 40.0 && last.path.elements().len() < 100);
}
