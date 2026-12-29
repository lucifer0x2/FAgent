//! How close lines stay to their path, how few they are, and paths made to be awkward.
use super::*;
use crate::scan;
use crate::tests::{icons, Random};
use crate::{Outline, StrokeStyle, ViewBox};
use kurbo::{Affine, Cap, Join, Shape};

fn path(d: &str) -> BezPath {
    scan(d).unwrap().outline
}

fn is_lines(path: &BezPath) -> bool {
    let curved = |el: &PathEl| matches!(el, PathEl::QuadTo(..) | PathEl::CurveTo(..));
    !path.elements().iter().any(curved)
}

/// The distance of `point` from the nearest line of a closed run of points.
fn away(point: Point, lines: &[Point]) -> f64 {
    let distances = lines.windows(2).map(|ends| {
        let along = ends[1] - ends[0];
        let t = (point - ends[0]).dot(along) / along.hypot2().max(1e-300);
        (point - (ends[0] + t.clamp(0.0, 1.0) * along)).hypot()
    });
    distances.fold(f64::INFINITY, f64::min)
}

/// How far a subpath and its lines are apart at most, in both directions.
fn apart(subpath: &[PathEl], lines: &[PathEl], tolerance: f64) -> f64 {
    let mut close = trace(subpath, tolerance / 10.0);
    close.push(close[0]);
    let mut drawn: Vec<Point> = lines.iter().flat_map(points).collect();
    drawn.push(drawn[0]);
    let out = close.iter().map(|p| away(*p, &drawn));
    let back = drawn.iter().map(|p| away(*p, &close));
    out.chain(back).fold(0.0, f64::max)
}

fn stroke(path: &BezPath, view: &ViewBox) -> BezPath {
    let style = StrokeStyle {
        width: view.longest() / 12.0,
        cap: Cap::Round,
        join: Join::Round,
        miter_limit: 4.0,
        dash: None,
    };
    Outline::stroke(path, &style, view, &mut 0).path
}

#[test]
fn lines_stay_close_and_enclose_what_the_path_does() {
    for (name, parts) in icons() {
        let size = match name.split_once('-').unwrap().0 {
            "phosphor" => 256.0,
            "bootstrap" => 16.0,
            "twemoji" => 36.0,
            _ => 24.0,
        };
        let view = ViewBox::new(&[size, size]).unwrap();
        for d in &parts {
            let path = path(d);
            for path in [stroke(&path, &view), path] {
                // As at 24 px and at 192 px.
                for tolerance in [size / 300.0, size / 2400.0] {
                    let lines = flatten(&path, tolerance);
                    assert!(is_lines(&lines));
                    let both = subpaths(&path).zip(subpaths(&lines));
                    let far = both
                        .map(|(a, b)| apart(a, b, tolerance))
                        .fold(0.0, f64::max);
                    assert!(far < 1.5 * tolerance, "{name}: {}", far / tolerance);
                    // A fill closes what is open, which the area of a path does not.
                    let (own, all) = (lines.area(), flatten(&path, tolerance / 50.0).area());
                    let edge = path.perimeter(tolerance);
                    let off = (own - all).abs() / edge;
                    assert!(off < 0.1 * tolerance, "{name}: {}", off / tolerance);
                }
            }
        }
    }
}

/// A circle of 8 px needs about 25 lines at this tolerance; two rows of curves around it no more.
#[test]
fn lines_run_over_several_curves_but_not_over_corners() {
    let count = |d: &str, tolerance: f64| flatten(&path(d), tolerance).elements().len();
    let circle = "M4 12a8 8 0 1 0 16 0 8 8 0 1 0-16 0z";
    let halves = "M4 12a8 8 0 0 0 2.343 5.657 8 8 0 0 0 5.657 2.343 8 8 0 0 0 5.657-2.343A8 8 0 0 0 20 12 8 8 0 0 0 4 12z";
    let (whole, many) = (count(circle, 0.08), count(halves, 0.08));
    assert!(whole <= 26 && many.abs_diff(whole) <= 2, "{whole} {many}");
    let square = flatten(&path("M2 2h9h9v9v9h-18z"), 0.08);
    // Corners stay where they are, and points along a side go.
    assert_eq!(square, path("M2 2L20 2L20 20L2 20L2 2z"));
    // A pie: the arc bulges, its ends and the middle do not move.
    let pie = flatten(&path("M12 12V2A10 10 0 0 1 22 12z"), 0.08);
    let at = |p: (f64, f64)| {
        pie.elements()
            .iter()
            .flat_map(points)
            .any(|q| q == p.into())
    };
    assert!(
        at((12.0, 12.0)) && at((12.0, 2.0)) && at((22.0, 12.0)),
        "{pie:?}"
    );
}

#[test]
fn a_tip_that_turns_back_is_not_cut_off() {
    // There and back again, a cusp, and a loop.
    for (d, tip) in [
        ("M2 2L20 2L2 2.01z", (20.0, 2.0)),
        ("M2 2C30 2 30 2 2 2.01z", (23.0, 2.0)),
        ("M4 20C24 2 0 2 20 20z", (12.0, 6.5)),
    ] {
        let lines = flatten(&path(d), 0.08);
        let far = apart(path(d).elements(), lines.elements(), 0.08);
        assert!(far < 0.2, "{d}: {far} {lines:?}");
        let near = lines.elements().iter().flat_map(points);
        let near = near
            .map(|p| (p - Point::from(tip)).hypot())
            .fold(f64::INFINITY, f64::min);
        assert!(near < 0.4, "{d}: {near}");
    }
}

#[test]
fn nothing_and_dots_are_no_trouble() {
    for d in ["M5 5", "M5 5z", "M5 5h0", "M5 5h0zM1 1", "M5 5l1e-9 0"] {
        let lines = flatten(&path(d), 0.1);
        assert!(lines.elements().iter().all(PathEl::is_finite), "{d}");
    }
    assert!(flatten(&BezPath::new(), 0.1).is_empty());
    for odd in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let lines = flatten(&path("M4 12a8 8 0 1 0 16 0 8 8 0 1 0-16 0z"), odd);
        assert!(is_lines(&lines) && lines.elements().iter().all(PathEl::is_finite));
    }
}

/// Whatever the parser lets through, filled and stroked: lines that are finite, near, and few.
#[test]
fn random_paths_become_sane_lines() {
    let rounds = std::env::var("ROUNDS").map_or(200, |rounds| rounds.parse().unwrap());
    let mut random = Random::new(2104);
    for round in 0..rounds {
        let size = [0.0, 1e-9, 1e-3, 1.0, 24.0, 24.0, 1e5][random.below(7)];
        let mut d = String::from("M0 0");
        for _ in 0..1 + random.below(8) {
            let letter = b"MLcCsSqQtTaAzZ"[random.below(14)];
            d.push(char::from(letter));
            let count = match letter.to_ascii_uppercase() {
                b'Z' => 0,
                b'C' => 6,
                b'S' | b'Q' => 4,
                b'A' => 7,
                _ => 2,
            };
            for index in 0..count {
                let value = match (letter.to_ascii_uppercase(), index) {
                    (b'A', 3 | 4) => random.below(2) as f64,
                    _ => match random.below(4) {
                        0 => 0.0,
                        1 => size,
                        _ => random.between(-size, size),
                    },
                };
                d.push_str(&format!(" {value}"));
            }
        }
        let Ok(path) = scan(&d) else { continue };
        let tolerance = [0.08, 0.003, 5.0][random.below(3)];
        for path in [stroke(&path.outline, &ViewBox::DEFAULT), path.outline] {
            let lines = flatten(&path, tolerance);
            let name = format!("round {round}, {tolerance}: {d}");
            assert!(is_lines(&lines), "{name}");
            assert!(lines.elements().iter().all(PathEl::is_finite), "{name}");
            let far = subpaths(&path).zip(subpaths(&lines));
            let far = far.map(|(a, b)| apart(a, b, tolerance)).fold(0.0, f64::max);
            // Curves over many thousands of units have a limit of their own.
            let limit = if size > 1e4 { 60.0 } else { 0.0 };
            assert!(far < 2.4 * tolerance + limit, "{name}: {}", far / tolerance);
        }
    }
    // The transform is not its business: lines of a moved path are moved lines.
    let ring = path("M4 12a8 8 0 1 0 16 0 8 8 0 1 0-16 0z");
    let moved = flatten(&(Affine::scale(2.0) * &ring), 0.16);
    assert_eq!(
        moved.elements().len(),
        flatten(&ring, 0.08).elements().len()
    );
}
