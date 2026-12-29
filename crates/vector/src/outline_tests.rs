//! Strokes as outlines, how much an outline covers, and path data made to be awkward.
use super::*;
use crate::limits::{MAX_COMMANDS, MAX_SCENE_DASHES};
use crate::scan;
use crate::tests::{icons, lines, Random};
use kurbo::{Affine, ParamCurve, ParamCurveArclen, ParamCurveNearest, PathSeg};
use std::f64::consts::{FRAC_PI_2, PI};

const ICON: StrokeStyle = StrokeStyle {
    width: 2.0,
    cap: Cap::Round,
    join: Join::Round,
    miter_limit: 4.0,
    dash: None,
};

fn path(d: &str) -> BezPath {
    scan(d).unwrap().outline
}

fn stroke(d: &str, style: StrokeStyle) -> Outline {
    Outline::stroke(
        &path(d),
        &style,
        &ViewBox::DEFAULT,
        &mut MAX_SCENE_DASHES.clone(),
    )
}

/// The share of `outline`'s ink that it covers, by looking at 40×40 places.
fn covered(outline: &Outline, even_odd: bool) -> f64 {
    const SIDE: usize = 40;
    let ink = outline.ink.unwrap();
    let step = |i: usize| (i as f64 + 0.5) / SIDE as f64;
    let places = (0..SIDE * SIDE).map(|i| {
        Point::new(
            ink.x0 + ink.width() * step(i % SIDE),
            ink.y0 + ink.height() * step(i / SIDE),
        )
    });
    let path = lines(&outline.path);
    let inside = places.filter(|&place| match path.winding(place) {
        turns if even_odd => turns % 2 != 0,
        turns => turns != 0,
    });
    inside.count() as f64 / (SIDE * SIDE) as f64
}

#[test]
fn the_area_of_icons_is_known_well_enough() {
    let near = |name: &str, outline: &Outline, even_odd: bool| {
        let estimate = outline.area / outline.ink.unwrap().area();
        let real = covered(outline, even_odd);
        assert!((estimate - real).abs() < 0.08, "{name}: {estimate} {real}");
    };
    for (name, parts) in icons() {
        for d in &parts {
            let path = path(d);
            let even_odd = name == "hero-user-solid";
            near(&name, &Outline::fill(&path, even_odd), even_odd);
        }
    }
    for (name, parts) in icons() {
        if ["lucide", "tabler"].iter().any(|set| name.starts_with(set)) {
            near(&name, &stroke(&parts[0], ICON), false);
        }
    }
}

#[test]
fn a_hole_counts_as_the_fill_rule_says() {
    let share = |d: &str, even_odd| Outline::fill(&path(d), even_odd).area;
    let same = "M0 0h10v10h-10zM2 2h6v6h-6z";
    let opposite = "M0 0h10v10h-10zM2 2v6h6v-6z";
    assert_eq!(share(same, false), 100.0);
    assert_eq!(share(same, true), 64.0);
    assert_eq!(share(opposite, false), 64.0);
    assert_eq!(share(opposite, true), 64.0);
    // Side by side in opposite directions: the area of the whole path is 0.
    assert_eq!(share("M0 0h4v4h-4zM6 0v4h4v-4z", false), 32.0);
    // Open subpaths are closed.
    assert_eq!(share("M0 0h10v10", false), 50.0);
    let line = Outline::fill(&path("M0 0h10"), false);
    assert_eq!((line.ink, line.area), (None, 0.0));
}

#[test]
fn a_stroke_covers_half_its_width_around_the_path() {
    let near = |outline: &Outline, bounds: [f64; 4]| {
        let ink = outline.ink.unwrap();
        for (a, b) in [ink.x0, ink.y0, ink.x1, ink.y1].into_iter().zip(bounds) {
            assert!((a - b).abs() < 1e-3, "{ink:?} {bounds:?}");
        }
    };
    let butt = StrokeStyle {
        cap: Cap::Butt,
        join: Join::Miter,
        ..ICON
    };
    near(&stroke("M4 4h16", ICON), [3.0, 3.0, 21.0, 5.0]);
    near(&stroke("M4 4h16", butt), [4.0, 3.0, 20.0, 5.0]);
    near(&stroke("M4 4h16v9", ICON), [3.0, 3.0, 21.0, 14.0]);
    near(&stroke("M4 4h16v9", butt), [4.0, 3.0, 21.0, 13.0]);
    // Below 29 degrees the miter limit of 4 makes it a bevel.
    let sharp = stroke("M4 4h16L4 6", butt).ink.unwrap();
    assert!(sharp.x1 < 21.1, "{sharp:?}");
    for none in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let style = StrokeStyle {
            width: none,
            ..ICON
        };
        assert!(stroke("M4 4h16", style).ink.is_none(), "{none}");
    }
}

/// What browsers draw for them, and what icon sets make dots with.
#[test]
fn a_subpath_without_a_length_is_a_dot_with_caps() {
    let square = StrokeStyle {
        cap: Cap::Square,
        ..ICON
    };
    let butt = StrokeStyle {
        cap: Cap::Butt,
        ..ICON
    };
    for d in ["M5 5h0", "M5 5z", "M5 5l0 0 0 0", "M5 5c0 0 0 0 0 0"] {
        let round = stroke(d, ICON);
        let ink = round.ink.unwrap();
        assert!((ink.width() - 2.0).abs() < 1e-3, "{d}: {ink:?}");
        assert!((round.area - std::f64::consts::PI).abs() < 0.1, "{d}");
        assert_eq!(stroke(d, square).ink, Some(Rect::new(4.0, 4.0, 6.0, 6.0)));
        assert!(stroke(d, butt).ink.is_none(), "{d}");
        let dashed = StrokeStyle {
            dash: Dashes::new(&[1.0, 1.0], 0.0),
            ..ICON
        };
        assert!(stroke(d, dashed).ink.is_none(), "{d}");
    }
    assert!(stroke("M5 5", ICON).ink.is_none(), "a move draws nothing");
    let both = stroke("M5 5h0M10 10h4", ICON).ink.unwrap();
    assert!((both.x0 - 4.0).abs() < 1e-3 && (both.x1 - 15.0).abs() < 1e-3);
}

/// Relative steps rarely add up to 0: the rest would be a side of its own, with a corner anywhere.
#[test]
fn what_rounding_leaves_at_the_end_of_a_subpath_is_no_corner() {
    let miter = StrokeStyle {
        join: Join::Miter,
        ..ICON
    };
    for d in [
        "M4 4h.1h.1h.1h9.7v10h-10z",
        "M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0z",
        "M3.1 11.3a8 8 0 0 0 8 8 8 8 0 0 0 8-8 8 8 0 0 0-8-8 8 8 0 0 0-8 8z",
    ] {
        let (ink, own) = (stroke(d, miter).ink.unwrap(), ink(&path(d)).unwrap());
        let around = own.inflate(1.001, 1.001);
        assert!(around.contains_rect(ink), "{d}: {ink:?} {own:?}");
    }
}

#[test]
fn a_dash_is_drawn_until_it_is_too_fine() {
    let dashed = |on: f64, off: f64, cap: Cap, left: &mut usize| {
        let style = StrokeStyle {
            dash: Dashes::new(&[on, off], 0.0),
            cap,
            ..ICON
        };
        Outline::stroke(&path("M0 4h24"), &style, &ViewBox::DEFAULT, left)
    };
    let mut left = MAX_SCENE_DASHES;
    let dashes = dashed(4.0, 2.0, Cap::Butt, &mut left);
    assert_eq!(MAX_SCENE_DASHES - left, 4);
    assert_eq!(dashes.path.segments().count(), 4 * 4);
    assert_eq!(dashes.alpha, 1.0);
    assert!((dashes.area - 32.0).abs() < 1e-9, "{}", dashes.area);
    // 24 / 0.004 is more than there may be.
    let solid = dashed(0.003, 0.001, Cap::Butt, &mut left);
    assert_eq!((MAX_SCENE_DASHES - left, solid.alpha), (4, 0.75));
    assert_eq!(solid.path.segments().count(), 4);
    // Round caps close these gaps.
    assert_eq!(dashed(0.001, 0.003, Cap::Round, &mut left).alpha, 1.0);
    // The scene has none left.
    let solid = dashed(4.0, 4.0, Cap::Butt, &mut 2);
    assert_eq!(solid.alpha, 0.5);
}

/// As legal as an icon: 4,096 curves, dashed as finely as allowed.
#[test]
fn the_largest_paths_give_outlines_of_a_bounded_size() {
    let curves = format!("M0 0{}", "t1 9".repeat(MAX_COMMANDS - 1));
    let d = path(&curves);
    let dash = Dashes::new(&[5.0, 5.0], 0.0);
    for style in [ICON, StrokeStyle { dash, ..ICON }] {
        let mut left = MAX_SCENE_DASHES;
        let outline = Outline::stroke(&d, &style, &ViewBox::DEFAULT, &mut left);
        let elements = outline.path.elements().len();
        assert!(elements < 40 * MAX_COMMANDS, "{elements}");
        assert!(MAX_SCENE_DASHES - left <= MAX_DASHES);
    }
}

/// Whatever the parser lets through, in any view box: an outline that is finite, near the path, and
/// not large.
#[test]
fn random_paths_have_sane_outlines() {
    const SIZES: [f64; 9] = [0.0, 1e-300, 1e-9, 1e-5, 0.01, 1.0, 24.0, 960.0, 1e5];
    let rounds = std::env::var("ROUNDS").map_or(4000, |rounds| rounds.parse().unwrap());
    let mut random = Random::new(4096);
    for round in 0..rounds {
        let size = SIZES[random.below(SIZES.len())];
        let mut d = String::from("M0 0");
        for _ in 0..1 + random.below(12) {
            let letter = b"MLlHvCcSsQqTtAazZ"[random.below(17)];
            d.push(char::from(letter));
            let count = match letter.to_ascii_uppercase() {
                b'Z' => 0,
                b'H' | b'V' => 1,
                b'C' => 6,
                b'S' | b'Q' => 4,
                b'A' => 7,
                _ => 2,
            };
            for index in 0..count {
                let value = match (letter.to_ascii_uppercase(), index) {
                    (b'A', 3 | 4) => random.below(2) as f64,
                    // Points that meet or line up make cusps.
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
        // With the dots, which are no segments.
        let all = path.outline.elements().iter().flat_map(points);
        let own = all.map(|p| Rect::from_points(p, p));
        let own = own.reduce(|all, p| all.union(p)).unwrap();
        let side = |random: &mut Random| [1e-30, 0.01, 24.0, 960.0, 1e5][random.below(5)];
        let view = ViewBox::new(&[side(&mut random), side(&mut random)]).unwrap();
        let width = [1e-30, 0.01, 1.0, 2.0, 50.0, 1e5][random.below(6)];
        let style = StrokeStyle {
            width,
            cap: [Cap::Round, Cap::Butt, Cap::Square][random.below(3)],
            join: [Join::Round, Join::Miter, Join::Bevel][random.below(3)],
            miter_limit: [1.0, 4.0, 100.0][random.below(3)],
            dash: match random.below(4) {
                0 => None,
                1 => Dashes::new(&[1.0, 2.0], 0.0),
                2 => Dashes::new(&[1e-30, 1e4], -3.0),
                _ => Dashes::new(&[3.0, 1.0, 0.1, 1.0, 7.0, 2.0, 0.5, 0.5], 1e5),
            },
        };
        let name = format!("round {round}: {d} {style:?} {view:?}");
        let mut left = MAX_SCENE_DASHES;
        let stroke = Outline::stroke(&path.outline, &style, &view, &mut left);
        for outline in [Outline::fill(&path.outline, round % 2 == 0), stroke] {
            let elements = outline.path.elements();
            let finite = elements.iter().flat_map(points).all(|p| p.is_finite());
            assert!(finite && outline.area.is_finite(), "{name}");
            assert!((0.0..=1.0).contains(&outline.alpha), "{name}");
            assert!(elements.len() < 200_000, "{name}: {}", elements.len());
            if let Some(ink) = outline.ink {
                let size = own.width().max(own.height());
                let room =
                    (style.miter_limit / 2.0).max(2.0) * width + 0.01 * (size + view.longest());
                let around = own.inflate(room, room);
                assert!(around.contains_rect(ink), "{name}: {ink:?} {own:?}");
            }
        }
    }
}

/// The clapper of a bell begins where two halves of its rim meet, which are strokes of their own.
#[test]
fn strokes_that_meet_are_joined_and_need_no_caps_there() {
    let bell = "M4 16h8M12 16h8M12 16v4";
    let joined = "M4 16h16M12 16v4";
    let (one, two) = (stroke(bell, ICON), stroke(joined, ICON));
    // The rim is one strand, and the clapper has a cap at its free end only.
    // There is a point more on both sides of the rim.
    assert_eq!(one.path.elements().len(), two.path.elements().len() + 2);
    let caps = |d: &str| {
        let outline = stroke(d, ICON).path;
        let curves = outline.elements().iter();
        curves
            .filter(|el| matches!(el, PathEl::CurveTo(..)))
            .count()
    };
    let cap = caps("M4 16h16") / 2;
    assert_eq!((caps(bell), caps(joined)), (3 * cap, 3 * cap));
    // Two ends that do not touch keep their caps, and so does everything that is not round.
    assert_eq!(caps("M4 16h8M12.1 16h8"), 4 * cap);
    let square = StrokeStyle {
        cap: Cap::Square,
        ..ICON
    };
    let apart = stroke(bell, square).path;
    assert_eq!(subpaths(&apart).count(), 3);
    // Four sides drawn one by one, in any direction, are a closed square.
    let sides = stroke("M4 4h16M20 20V4M4 20h16M4 4v16", ICON).path;
    let square = stroke("M4 4h16v16h-16z", ICON).path;
    assert_eq!(sides.elements().len(), square.elements().len());
}

/// Joined or not, a stroke covers the same.
#[test]
fn joining_strokes_changes_nothing_that_they_cover() {
    let mut random = Random::new(16);
    for round in 0..60 {
        // A few points that many strokes begin and end at.
        let points: Vec<Point> = (0..4)
            .map(|_| Point::new(random.between(4.0, 20.0), random.between(4.0, 20.0)))
            .collect();
        let mut path = BezPath::new();
        for _ in 0..2 + random.below(4) {
            let [a, b, c, d] = [(); 4].map(|()| points[random.below(4)]);
            path.move_to(a);
            match random.below(3) {
                0 => path.line_to(b),
                1 => path.quad_to(c, b),
                _ => path.curve_to(c, d, b),
            }
        }
        let own = lines(&Outline::stroke(&path, &ICON, &ViewBox::DEFAULT, &mut 0).path);
        // Each by itself, as it was drawn.
        let each: Vec<BezPath> = subpaths(&path)
            .map(|subpath| {
                let subpath = BezPath::from_vec(subpath.to_vec());
                lines(&Outline::stroke(&subpath, &ICON, &ViewBox::DEFAULT, &mut 0).path)
            })
            .collect();
        for _ in 0..400 {
            let at = Point::new(random.between(0.0, 24.0), random.between(0.0, 24.0));
            let near = |path: &BezPath| {
                let away = path.segments().map(|s| s.nearest(at, 1e-3).distance_sq);
                away.fold(f64::INFINITY, f64::min) < 1e-3
            };
            let inside = each.iter().any(|path| path.winding(at) != 0);
            if inside != (own.winding(at) != 0) {
                assert!(
                    near(&own) || each.iter().any(near),
                    "{round}: {at} {path:?}"
                );
            }
        }
    }
}

/// Both ends of a small turn lie in the line, which covers all of it, or nearly. Without any cap its
/// inner side would take away from the line.
#[test]
fn a_turn_smaller_than_the_stroke_leaves_no_hole_in_what_it_begins_and_ends_on() {
    for turn in [
        "M11.7 12a.3.3 0 0 1 .6 0",
        "M11.25 12a.75.75 0 0 1 1.5 0",
        "M11.5 12V11.6H12.5V12",
        "M12 12c-.1-.2-.2-.2-.1.2",
        // From the line to the one that crosses it.
        "M11.8 12c0-.3.1-.3.2-.2M12 4v16",
    ] {
        let path = path(&format!("M4 12h16{turn}"));
        let outline = Outline::stroke(&path, &ICON, &ViewBox::DEFAULT, &mut 0);
        let outline = lines(&outline.path);
        for place in 0..60 * 60 {
            let at = |i: usize| 10.0 + 4.0 * (i as f64 + 0.4637) / 60.0;
            let place = Point::new(at(place % 60), at(place / 60));
            let (away, _) = nearest(&path, place);
            if (away - 1.0).abs() > 0.02 {
                assert_eq!(outline.winding(place) != 0, away < 1.0, "{turn}: {place}");
            }
        }
    }
}

/// Closed subpaths, turned both ways: smaller than a wide stroke, so that nothing inside stays
/// open, and large ones with tight corners, whose inside must stay open.
const CLOSED: [&str; 14] = [
    "M7 7.5a.5.5 0 1 0 1 0 .5.5 0 1 0-1 0z",
    "M6.5 7.5a1 1 0 1 0 2 0 1 1 0 1 0-2 0z",
    "M7.4 7.5a.1.1 0 1 0 .2 0 .1.1 0 1 0-.2 0z",
    "M6.6 7.5a.9.3 0 1 0 1.8 0 .9.3 0 1 0-1.8 0z",
    "M7 7a.9.3 30 1 0 1.55885.9.9.3 30 1 0-1.55885-.9z",
    "M7 7.2q0-.2.2-.2h.6q.2 0 .2.2v.6q0 .2-.2.2h-.6q-.2 0-.2-.2z",
    "M6.8 7.5q.7-.3 1.4 0-.7.3-1.4 0z",
    "M7 7q.9.2 1 1.1Q7.1 7.9 7 7z",
    "M7.5 6.8c.2.5.5.7.5 1a.5.5 0 0 1-1 0c0-.3.3-.5.5-1z",
    "M7 7c.9 0 .9 1 0 1 .5-.3.5-.7 0-1z",
    TWISTED,
    "M7 7h.4v.4H7z",
    "M4 4.5q0-.5.5-.5h7q.5 0 .5.5v5q0 .5-.5.5h-7q-.5 0-.5-.5z",
    "M3 7.5a6 2.6 0 1 0 12 0 6 2.6 0 1 0-12 0z",
];

const TWISTED: &str = "M7 7c1.2.9 0 .9 1 0s0 1.2-1 0z";

/// The truth about a stroke: a place is in it when the path is no further than half the width.
/// Only at corners does it depend on the join, and there nothing is asked of joins but round ones.
#[test]
fn a_curve_tighter_than_its_stroke_leaves_no_hole() {
    const SIDE: usize = 40;
    let mut wrong = Vec::new();
    let mut open = 0;
    for d in CLOSED {
        let forward = path(d);
        let unclosed = path(d.trim_end_matches('z'));
        for (way, path) in [
            ("forward", forward.clone()),
            ("backward", forward.reverse_subpaths()),
            ("without z", unclosed),
        ] {
            // The side that only `z` draws is missing.
            let mut ends = path.elements().iter().filter_map(PathEl::end_point);
            if way == "without z" && ends.next().unwrap().distance(ends.next_back().unwrap()) > 1e-9
            {
                continue;
            }
            let inner = lines(&path);
            for (index, width) in [0.8, 1.0, 1.5, 2.0, 3.0].into_iter().enumerate() {
                let own = ink(&path).unwrap();
                for join in [Join::Round, Join::Miter, Join::Bevel] {
                    // Around a corner this sharp other joins leave places open that the rest of
                    // the same turn covers, whatever the size.
                    if d == TWISTED && (join != Join::Round || way == "without z") {
                        continue;
                    }
                    let cap = [Cap::Round, Cap::Butt, Cap::Square][index % 3];
                    // The square caps of a subpath that only looks closed stand out.
                    if way == "without z" && cap == Cap::Square {
                        continue;
                    }
                    let style = StrokeStyle {
                        width,
                        cap,
                        join,
                        miter_limit: 4.0,
                        dash: None,
                    };
                    let outline = Outline::stroke(&path, &style, &ViewBox::DEFAULT, &mut 0);
                    let outline = lines(&outline.path);
                    let around = own.inflate(width, width);
                    // Without `z` a subpath has caps where it begins and ends.
                    let round = join == Join::Round && (way != "without z" || cap == Cap::Round);
                    let mut missing = 0;
                    let mut added = 0;
                    for i in 0..SIDE * SIDE {
                        let at = |i: usize| (i as f64 + 0.4637) / SIDE as f64;
                        let place = Point::new(
                            around.x0 + around.width() * at(i % SIDE),
                            around.y0 + around.height() * at(i / SIDE),
                        );
                        let (away, at_corner) = nearest(&path, place);
                        let covered = outline.winding(place) != 0;
                        // Curves are offset with a tolerance.
                        if (away - width / 2.0).abs() < 0.015 || (at_corner && !round) {
                            continue;
                        }
                        let inside = away < width / 2.0;
                        missing += usize::from(inside && !covered);
                        added += usize::from(!inside && covered);
                        open += usize::from(!inside && inner.winding(place) != 0);
                    }
                    if missing + added > 0 {
                        wrong.push(format!("{d} {way} {style:?}: -{missing} +{added}"));
                    }
                }
            }
        }
    }
    assert!(open > 1000, "wide shapes stay open inside: {open}");
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// Loops of any form, most of them smaller than their stroke, and some with a hole to keep.
#[test]
fn random_loops_are_stroked_as_far_as_half_the_width() {
    let mut random = Random::new(61);
    let (mut inside, mut open) = (0, 0);
    for round in 0..150 {
        let size = [0.3, 1.0, 1.0, 12.0][round % 4];
        let mut point = || Point::new(random.between(0.0, size), random.between(0.0, size));
        let mut path = BezPath::new();
        path.move_to(point());
        for _ in 0..1 + round % 3 {
            path.curve_to(point(), point(), point());
        }
        path.close_path();
        let width = random.between(0.5, 3.0);
        let style = StrokeStyle { width, ..ICON };
        let outline = Outline::stroke(&path, &style, &ViewBox::DEFAULT, &mut 0);
        let (ink, outline, loops) = (outline.ink.unwrap(), lines(&outline.path), lines(&path));
        for _ in 0..200 {
            let x = random.between(ink.x0, ink.x1);
            let place = Point::new(x, random.between(ink.y0, ink.y1));
            let (away, _) = nearest(&path, place);
            // A hole is filled up to where the furthest place of the loop is half a width away.
            let steps = |segment: PathSeg| (0..64).map(move |i| segment.eval(i as f64 / 64.0));
            let away_from = |point: Point| point.distance(place);
            let far = path.segments().flat_map(steps).map(away_from);
            let edges = [away, far.fold(0.0, f64::max)];
            if edges.iter().any(|edge| (edge - width / 2.0).abs() < 0.02) {
                continue;
            }
            let covered = outline.winding(place) != 0;
            assert_eq!(
                covered,
                away < width / 2.0,
                "{round}: {place} {path:?} {width}"
            );
            inside += usize::from(covered);
            open += usize::from(!covered && loops.winding(place) != 0);
        }
    }
    assert!(inside > 10_000 && open > 100, "{inside} {open}");
}

/// Curves that are their own mirror image, as roofs, smiles and arches are: turned, drawn from both
/// ends, and as quadratics. The outline is right for them. To ask kurbo whether a place is in it is
/// what goes wrong ([`lines`]).
#[test]
fn a_curve_that_mirrors_itself_is_stroked_like_any_other() {
    let house = icons().into_iter().find(|(name, _)| name == "lucide-house");
    let mut paths = vec![path(&house.unwrap().1[0])];
    for index in 0..72 {
        let (w, h) = ([4.0, 6.0, 10.0, 16.0][index % 4], (1 + index % 12) as f64);
        let arm = w * [0.125, 0.25, 0.4][index % 3];
        let mut curve = BezPath::new();
        curve.move_to((0.0, 0.0));
        match index % 5 {
            0 => curve.quad_to((w / 2.0, h), (w, 0.0)),
            _ => curve.curve_to((arm, h), (w - arm, h), (w, 0.0)),
        }
        let turned = Affine::rotate([0.0, FRAC_PI_2, PI, 0.7, 1.9][index / 5 % 5]) * curve;
        paths.push(turned.reverse_subpaths());
        paths.push(turned);
    }
    let mut looked = 0;
    for (index, path) in paths.iter().enumerate() {
        let width = [1.0, 1.5, 2.0][index % 3];
        let style = StrokeStyle { width, ..ICON };
        let outline = Outline::stroke(path, &style, &ViewBox::DEFAULT, &mut 0);
        let (ink, outline) = (outline.ink.unwrap(), lines(&outline.path));
        for place in 0..24 * 24 {
            let at = |i: usize| (i as f64 + 0.4637) / 24.0;
            let place = Point::new(
                ink.x0 + ink.width() * at(place % 24),
                ink.y0 + ink.height() * at(place / 24),
            );
            let (away, _) = nearest(path, place);
            if (away - width / 2.0).abs() > 0.02 {
                let covered = outline.winding(place) != 0;
                assert_eq!(covered, away < width / 2.0, "{place} {width} {path:?}");
                looked += 1;
            }
        }
    }
    assert!(looked > 60_000, "{looked}");
}

/// What is right already stays as it is, however small.
#[test]
fn only_a_hole_that_is_there_is_filled() {
    let as_kurbo_does = |d: &str, width: f64| {
        let style = StrokeStyle { width, ..ICON };
        let stroke = Stroke::new(width).with_miter_limit(MITER_LIMIT);
        let tolerance = ViewBox::DEFAULT.longest() / 4096.0;
        let plain = kurbo::stroke(path(d), &stroke, &StrokeOpts::default(), tolerance);
        self::stroke(d, style).path == plain
    };
    // The corners of a square, a circle as wide as its stroke, and shapes with an inside.
    for d in ["M7 7h1v1h-1z", CLOSED[1], CLOSED[12], CLOSED[13]] {
        assert!(as_kurbo_does(d, 2.0), "{d}");
    }
    assert!(!as_kurbo_does(CLOSED[0], 2.0));
    // It takes some lines, and nothing outside.
    let dot = stroke(CLOSED[0], ICON);
    assert!(dot.path.elements().len() < 90);
    assert!(Rect::new(5.99, 5.99, 9.01, 9.01).contains_rect(dot.ink.unwrap()));
}

/// How far `path` is from `place`, and whether its nearest point is a corner or an end.
fn nearest(path: &BezPath, place: Point) -> (f64, bool) {
    let nearest = path.segments().map(|segment| {
        let nearest = segment.nearest(place, 1e-10);
        (nearest.distance_sq.sqrt(), segment, nearest.t)
    });
    let (away, segment, t) = nearest.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    // On a side the way to the place is at right angles to the path.
    let step = |t: f64| segment.eval((t + 1e-4).min(1.0)) - segment.eval((t - 1e-4).max(0.0));
    let (along, to) = (step(t).normalize(), place - segment.eval(t));
    (away, along.dot(to).abs() > 1e-4)
}

/// Dashes are looked for along the path, by a walk of its own: a place shows when the pattern says so
/// there, or within half of the width of a dash that has caps.
#[test]
fn dashes_and_their_caps_are_where_the_lengths_say() {
    const WIDTH: f64 = 0.5;
    let paths = [
        "M1 1h22",
        "M2 2h9v12h8v7",
        "M4 4h16v13H4z",
        "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20",
        "M2 20C2 4 22 20 22 4M3 3h9",
    ];
    let patterns: [&[f64]; 5] = [
        &[3.0, 2.0],
        &[4.0, 1.5, 0.75, 1.5],
        &[4.0, 1.2, 0.5, 1.2, 0.5, 1.2],
        &[3.0, 1.0, 2.0, 1.25, 1.0, 1.5, 0.25, 1.75],
        &[0.01, 1.5],
    ];
    let mut seen = [0; 2];
    for (d, lengths) in paths.iter().flat_map(|d| patterns.map(|p| (d, p))) {
        for (cap, offset) in [Cap::Butt, Cap::Round, Cap::Square]
            .into_iter()
            .flat_map(|cap| [0.0, 1.3, -2.0, 25.5].map(|offset| (cap, offset)))
        {
            let style = StrokeStyle {
                width: WIDTH,
                cap,
                join: Join::Miter,
                dash: Dashes::new(lengths, offset),
                ..ICON
            };
            let outline = lines(&stroke(d, style).path);
            let period: f64 = lengths.iter().sum();
            // How far `at` is from the nearest dash that a subpath of `length` has.
            let away = |at: f64, length: f64, closed: bool| {
                let first = -((offset / period).abs().ceil() + 2.0) * period - offset;
                let (mut from, mut nearest) = (first, f64::INFINITY);
                while from < length {
                    for pair in lengths.chunks(2) {
                        let (start, end) = (from.max(0.0), (from + pair[0]).min(length));
                        from += pair[0] + pair[1];
                        if start < end {
                            // The other way round it is as far.
                            let turns = if closed {
                                [0.0, length, -length]
                            } else {
                                [0.0; 3]
                            };
                            let far = turns.map(|t| (start - at - t).max(at + t - end).max(0.0));
                            nearest = far.into_iter().fold(nearest, f64::min);
                        }
                    }
                }
                nearest
            };
            let whole = path(d);
            for subpath in subpaths(&whole) {
                let subpath: BezPath = subpath.iter().copied().collect();
                let closed = matches!(subpath.elements().last(), Some(PathEl::ClosePath));
                let length = subpath.perimeter(1e-9);
                let mut walked = 0.0;
                for segment in subpath.segments() {
                    let own = segment.arclen(1e-9);
                    for step in 0..40 {
                        let at = own * (f64::from(step) + 0.5) / 40.0;
                        let place = segment.eval(segment.inv_arclen(at, 1e-9));
                        let far = away(walked + at, length, closed);
                        let caps = if cap == Cap::Butt { 0.0 } else { WIDTH / 2.0 };
                        // Too close to an end to tell, or around a corner from it.
                        let near_corner = at.min(own - at) < WIDTH;
                        if (far - caps).abs() < 0.03 || near_corner && far > 0.0 {
                            continue;
                        }
                        let shows = far < caps || far == 0.0;
                        let name =
                            format!("{d} {lengths:?} {offset} {cap:?} at {:.2}", walked + at);
                        assert_eq!(outline.winding(place) != 0, shows, "{name}");
                        seen[usize::from(shows)] += 1;
                    }
                    walked += own;
                }
            }
        }
    }
    assert!(seen[0] > 5_000 && seen[1] > 10_000, "{seen:?}");
}

#[test]
fn dashes_without_a_place_for_them_count_for_what_they_cover() {
    let dash = Dashes::new(&[0.003, 0.001, 0.001, 0.003], 0.0);
    let fine = |cap| stroke("M0 4h24", StrokeStyle { dash, cap, ..ICON });
    assert_eq!(fine(Cap::Butt).alpha, 0.5);
    assert_eq!(fine(Cap::Round).alpha, 1.0);
    // Two dashes in each of the periods.
    let dash = Dashes::new(&[2.0, 1.0, 2.0, 1.0], 0.5);
    let mut left = 9;
    let style = StrokeStyle { dash, ..ICON };
    Outline::stroke(&path("M0 4h24"), &style, &ViewBox::DEFAULT, &mut left);
    assert_eq!(left, 1);
}

/// A corner of 20° is 5.8 widths long, one of 3° 38.2.
#[test]
fn a_miter_is_as_long_as_its_limit_allows() {
    for (corner, limit, tip) in [
        (20_f64, 4.0, false),
        (20.0, 5.7, false),
        (20.0, 5.8, true),
        (20.0, 100.0, true),
        (3.0, 38.0, false),
        (3.0, 39.0, true),
    ] {
        let (sin, cos) = corner.to_radians().sin_cos();
        let joined = format!("M21 12h-9l{} {}", 9.0 * cos, 9.0 * sin);
        let style = StrokeStyle {
            join: Join::Miter,
            cap: Cap::Butt,
            miter_limit: limit,
            ..ICON
        };
        // The coarse strokes of a scene that has no work left have miters of their own.
        for work in [MAX_SCENE_WORK, 0] {
            let mut budget = Budget {
                work,
                ..Budget::default()
            };
            let curved = format!("{joined}q1 1 2 0");
            let d = if work == 0 { &curved } else { &joined };
            let view = &ViewBox::DEFAULT;
            let outline = Outline::stroke_within(&path(d), &style, view, &mut budget);
            let reach = 12.0 - outline.ink.unwrap().x0;
            // Half of that, along the middle of the corner.
            let whole = 1.0 / (corner / 2.0).to_radians().tan();
            assert_eq!(
                (reach - whole).abs() < 0.05,
                tip,
                "{corner} {limit} {work}: {reach} of {whole}"
            );
            assert!(tip || reach < 1.1, "{limit} {work}: {reach}");
        }
    }
}
