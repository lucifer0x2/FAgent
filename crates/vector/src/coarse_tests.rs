//! What strokes take, and that one without any work left is coarser but neither wrong nor missing.
use crate::limits::{MAX_SCENE_WORK, MAX_WORK};
use crate::tests::{icons, lines, Random};
use crate::{scan, Budget, Outline, StrokeStyle, ViewBox};
use kurbo::{BezPath, Cap, Join, ParamCurveNearest, Point, Rect, Shape, Stroke, StrokeOpts};

const ICON: StrokeStyle = StrokeStyle {
    width: 2.0,
    cap: Cap::Round,
    join: Join::Round,
    miter_limit: 4.0,
    dash: None,
};

/// The stroke of `d` with so much `work`, and how much of that it took.
fn stroke(d: &str, style: &StrokeStyle, side: f64, work: usize) -> (Outline, usize) {
    let view = ViewBox::new(&[side, side]).unwrap();
    let mut budget = Budget {
        work,
        ..Budget::default()
    };
    let stroke = Outline::stroke_within(&scan(d).unwrap().outline, style, &view, &mut budget);
    (stroke, work - budget.work)
}

/// The path data of the icons with the longest side of their view box.
fn paths() -> impl Iterator<Item = (String, String, f64)> {
    icons().into_iter().flat_map(|(name, parts)| {
        let side = match name.split('-').next().unwrap() {
            "phosphor" => 256.0,
            "bootstrap" => 16.0,
            "twemoji" => 36.0,
            _ => 24.0,
        };
        parts.into_iter().map(move |d| (name.clone(), d, side))
    })
}

/// How far from the edge of `one` places are that only one of the two covers, at most.
fn apart(one: &BezPath, other: &BezPath) -> f64 {
    const SIDE: usize = 32;
    let (one, other) = (&lines(one), &lines(other));
    let bounds = |path: &BezPath| crate::ink(path).unwrap();
    let around: Rect = bounds(one).union(bounds(other));
    let at = |i: usize| (i as f64 + 0.4637) / SIDE as f64;
    let places = (0..SIDE * SIDE).map(|i| {
        Point::new(
            around.x0 + around.width() * at(i % SIDE),
            around.y0 + around.height() * at(i / SIDE),
        )
    });
    let differ = places.filter(|at| (one.winding(*at) != 0) != (other.winding(*at) != 0));
    let edge = |at: Point| {
        let away = one.segments().map(|s| s.nearest(at, 1e-6).distance_sq);
        away.fold(f64::INFINITY, f64::min).sqrt()
    };
    differ.map(edge).fold(0.0, f64::max)
}

#[test]
fn icons_take_little_of_the_work_there_is() {
    let mut all = 0;
    for (name, d, side) in paths() {
        for join in [Join::Round, Join::Miter, Join::Bevel] {
            let style = StrokeStyle {
                width: side / 12.0,
                join,
                ..ICON
            };
            let (outline, taken) = stroke(&d, &style, side, MAX_SCENE_WORK);
            assert!((1..=250).contains(&taken), "{name}: {taken}");
            all += taken;
            // Neither what a path may take nor what a scene has left touches it.
            let (same, _) = stroke(&d, &style, side, MAX_WORK);
            assert_eq!(outline.path, same.path, "{name}");
        }
    }
    assert!(all < MAX_SCENE_WORK / 100, "{all}");
}

#[test]
fn a_stroke_without_work_is_coarser_but_right() {
    const SHARP: &str = "M4 6q8-3 16 0-8-9-16 0z";
    // Corners of curves and lines, one too sharp for a miter, and dots that need their middle.
    let own = [
        "M4 4h9q5 0 5 5v9h-7q-7 0-7-7z",
        "M3 20Q12 3 21 20",
        SHARP,
        "M4 19Q6 6 19 5",
        "M7 7.5a.5.5 0 1 0 1 0 .5.5 0 1 0-1 0z",
        "M7 7q.9.2 1 1.1Q7.1 7.9 7 7z",
        "M7 7h.4v.4H7z",
    ];
    let own = own.map(|d| (d.to_owned(), d.to_owned(), 24.0));
    for (name, d, side) in paths().chain(own) {
        for join in [Join::Round, Join::Miter] {
            for cap in [Cap::Round, Cap::Butt] {
                let style = StrokeStyle {
                    width: side / 12.0,
                    cap,
                    join,
                    miter_limit: 4.0,
                    dash: None,
                };
                let (fine, _) = stroke(&d, &style, side, MAX_SCENE_WORK);
                let (coarse, taken) = stroke(&d, &style, side, 0);
                assert_eq!(taken, 0);
                let apart = apart(&fine.path, &coarse.path) * 24.0 / side;
                // The bevel in the place of a miter that is too long becomes round.
                let most = if name == SHARP && join == Join::Miter {
                    1.0
                } else {
                    0.2
                };
                assert!(apart < most, "{name} {join:?} {cap:?}: {apart}");
            }
        }
    }
}

/// What the stroke of `d` would be if work did not matter.
fn unbounded(d: &str, width: f64) -> BezPath {
    let stroke = Stroke::new(width).with_caps(Cap::Butt);
    let tolerance = ViewBox::DEFAULT.longest() / 4096.0;
    let path = scan(d).unwrap().outline;
    kurbo::stroke(path, &stroke, &StrokeOpts::default(), tolerance)
}

/// A drawing in one line. Each curve might take more than its share, but none does.
#[test]
fn many_curves_are_stroked_as_well_as_few() {
    // As a pen draws loops, and as some programs write curves that begin at a corner.
    let loops = "c.4-1.6 1-1.6 1 0s-1.2 1.6-.7 0".repeat(200);
    let hooks = "c0 0 .3 1.5 .7 .2".repeat(33);
    for d in [loops, hooks] {
        let d = format!("M1 12{d}");
        let style = StrokeStyle {
            width: 0.4,
            cap: Cap::Butt,
            ..ICON
        };
        let (outline, taken) = stroke(&d, &style, 24.0, MAX_SCENE_WORK);
        assert!(taken < MAX_WORK, "{taken}");
        assert_eq!(outline.path, unbounded(&d, 0.4), "{d}");
    }
}

/// Too many curves in one subpath, in a scene that has work left: nobody sees the lines.
#[test]
fn a_coarse_stroke_with_work_is_close_to_the_path() {
    let row = format!("q.11.9.22 0{}l-22 1.5", "t.22 0".repeat(99));
    let waves = format!("M1 1{}", row.repeat(14));
    let style = StrokeStyle {
        width: 0.1,
        cap: Cap::Butt,
        ..ICON
    };
    let (coarse, taken) = stroke(&waves, &style, 24.0, MAX_SCENE_WORK);
    assert!((MAX_WORK / 2..=MAX_WORK).contains(&taken), "{taken}");
    assert_ne!(coarse.path, unbounded(&waves, 0.1));
    let path = scan(&waves).unwrap().outline;
    let covered = lines(&coarse.path);
    let mut random = Random::new(7);
    let mut inside = 0;
    for _ in 0..1000 {
        let place = Point::new(random.between(0.0, 24.0), random.between(0.0, 24.0));
        let away = path.segments().map(|s| s.nearest(place, 1e-9).distance_sq);
        let away = away.fold(f64::INFINITY, f64::min).sqrt();
        if (away - 0.05).abs() > 0.03 {
            assert_eq!(covered.winding(place) != 0, away < 0.05, "{place}");
            inside += usize::from(away < 0.05);
        }
    }
    assert!(inside > 50, "{inside}");
}

/// The slowest that a search found, and what they were before there was a budget: up to 570 ms and
/// 600,000 elements for 16 KiB.
#[test]
fn the_slowest_paths_end_within_their_budget() {
    let slow = [
        ("M2 1s-.1 0 5 1z", 7.0, Cap::Butt),
        ("M2 2s0 -.1 5 -3z", 13.0, Cap::Butt),
        ("M0 3S9 1 9 2Z", 13.0, Cap::Square),
        ("M2 5s-.1 0 5 1", 4.0, Cap::Round),
        ("M3 9s.1 0 0 9T3 1s-1 5 2 3", 30.0, Cap::Round),
        ("M2 -3v-3z", 30.0, Cap::Butt),
    ];
    // One scene with all of them, more than it has work for.
    let mut budget = Budget::default();
    for (unit, width, cap) in slow {
        let commands = unit.bytes().filter(u8::is_ascii_alphabetic).count();
        for times in [64, (16_384 / unit.len()).min(4096 / commands)] {
            let d = unit.repeat(times);
            let style = StrokeStyle { width, cap, ..ICON };
            let path = scan(&d).unwrap().outline;
            let view = ViewBox::new(&[0.024, 0.024]).unwrap();
            for turn in 0..6 {
                let before = budget.work;
                let outline = Outline::stroke_within(&path, &style, &view, &mut budget);
                assert!(outline.ink.is_some(), "{unit} {turn}");
                let elements = outline.path.elements().len();
                assert!(elements < 100_000, "{unit}: {elements}");
                assert!(before - budget.work <= MAX_WORK, "{unit}");
            }
        }
    }
    assert_eq!(budget.work, 0);
}

/// Who comes first gets the work, and the same scene is always the same.
#[test]
fn a_scene_shares_its_work_in_order() {
    let heavy = "M2 1s-.1 0 5 1z".repeat(1092);
    let round = "M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0z";
    let scene = |ds: &[&str]| {
        let mut budget = Budget::default();
        let paths = ds.iter().map(|d| scan(d).unwrap().outline);
        let strokes = paths
            .map(|path| Outline::stroke_within(&path, &ICON, &ViewBox::DEFAULT, &mut budget).path);
        strokes.collect::<Vec<_>>()
    };
    let mut ds = vec![heavy.as_str(); 40];
    ds.insert(0, round);
    ds.push(round);
    let strokes = scene(&ds);
    let (first, last) = (&strokes[0], &strokes[41]);
    assert_eq!(*first, stroke(round, &ICON, 24.0, MAX_WORK).0.path);
    assert_ne!(first, last);
    assert!(apart(first, last) < 0.2);
    assert!(strokes == scene(&ds));
}
