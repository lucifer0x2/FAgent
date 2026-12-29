//! How far ink goes, against the outline that kurbo makes of the same stroke.
use super::*;
use crate::vector::{Color, Ink};
use fagent_vector::kurbo::{self, Affine, BezPath, Cap, Join, StrokeOpts};

const CAPS: [(&str, Cap); 3] = [
    ("butt", Cap::Butt),
    ("round", Cap::Round),
    ("square", Cap::Square),
];
const JOINS: [(&str, Join); 3] = [
    ("miter", Join::Miter),
    ("round", Join::Round),
    ("bevel", Join::Bevel),
];

fn shape(d: &str, stroke: Option<(f64, &'static str, &'static str)>) -> Shape {
    let ink = Ink {
        color: Color::Current,
        opacity: 1.0,
    };
    let stroke = stroke.map(|(width, cap, join)| Stroke {
        ink: ink.clone(),
        width,
        cap,
        join,
        dash: None,
    });
    Shape {
        d: d.into(),
        fill: Some(ink),
        stroke,
        even_odd: false,
        opacity: 1.0,
    }
}

/// How far the ink of `shape` goes towards `to`, to 1e-9.
fn furthest(shape: &Shape, to: Vec2) -> f64 {
    let reach = Reach::new(shape).unwrap();
    let is_within = |most: f64| reach.is_within(&Side { to, most }, &mut 1_000).unwrap();
    let (mut near, mut far) = (-1e3, 1e3);
    assert!(!is_within(near) && is_within(far));
    while far - near > 1e-10 {
        let most = (near + far) / 2.0;
        if is_within(most) {
            far = most;
        } else {
            near = most;
        }
    }
    far
}

const RIGHT: Vec2 = Vec2::new(1.0, 0.0);
const LEFT: Vec2 = Vec2::new(-1.0, 0.0);
const DOWN: Vec2 = Vec2::new(0.0, 1.0);

#[test]
fn caps_joins_and_curves_reach_as_far_as_they_are_painted() {
    let half = 0.5_f64.sqrt();
    let aslant = Vec2::new(half, half);
    for (d, stroke, to, expected) in [
        ("M2 5h9", None, RIGHT, 11.0),
        // To the top of the curve and not to its control points.
        ("M2 5q4 8 8 0z", None, DOWN, 9.0),
        ("M2 5h9", Some((2.0, "butt", "miter")), RIGHT, 11.0),
        ("M2 5h9", Some((2.0, "butt", "miter")), DOWN, 6.0),
        ("M2 5h9", Some((2.0, "round", "miter")), RIGHT, 12.0),
        ("M2 5h9", Some((2.0, "round", "miter")), LEFT, -1.0),
        ("M2 5h9", Some((2.0, "square", "miter")), RIGHT, 12.0),
        (
            "M2 5h9",
            Some((2.0, "square", "miter")),
            aslant,
            18.0 * half,
        ),
        (
            "M2 5h9",
            Some((2.0, "round", "miter")),
            aslant,
            16.0 * half + 1.0,
        ),
        // A corner of 90 degrees, open and closed.
        ("M2 2h9v9", Some((2.0, "butt", "miter")), RIGHT, 12.0),
        ("M2 2h9v9", Some((2.0, "butt", "miter")), DOWN, 11.0),
        (
            "M2 2h9v9H2z",
            Some((2.0, "butt", "miter")),
            aslant,
            24.0 * half,
        ),
        (
            "M2 2h9v9H2z",
            Some((2.0, "butt", "round")),
            aslant,
            22.0 * half + 1.0,
        ),
        (
            "M2 2h9v9H2z",
            Some((2.0, "butt", "bevel")),
            aslant,
            23.0 * half,
        ),
        // Pointed: 29 degrees are a miter of nearly 4, and 28 are too many.
        (
            "M0 0L10 2.6L0 5.2",
            Some((2.0, "butt", "miter")),
            RIGHT,
            10.0 + 1.0 / (0.26_f64.atan().sin()),
        ),
        (
            "M0 0L10 2.4L0 4.8",
            Some((2.0, "butt", "miter")),
            RIGHT,
            10.0 + 0.24_f64.atan().sin(),
        ),
        // Dots.
        ("M5 5h0", Some((2.0, "round", "miter")), RIGHT, 6.0),
        ("M5 5z", Some((2.0, "round", "miter")), RIGHT, 6.0),
        (
            "M5 5h0",
            Some((2.0, "square", "miter")),
            RIGHT,
            5.0 + SQRT_2,
        ),
    ] {
        let found = furthest(&shape(d, stroke), to);
        assert!(
            (found - expected).abs() < 1e-8,
            "{d} {stroke:?} {to:?}: {found} {expected}"
        );
    }
    // The gaps of a dash are not looked at: its caps could be anywhere.
    let mut dashed = shape("M2 5h9", Some((2.0, "round", "miter")));
    dashed.stroke.as_mut().unwrap().dash = Some([1.0, 2.0]);
    assert!((furthest(&dashed, DOWN) - 6.0).abs() < 1e-8);
    dashed.stroke.as_mut().unwrap().cap = "butt";
    assert!((furthest(&dashed, RIGHT) - 11.0).abs() < 1e-8);
}

#[test]
fn only_what_is_near_a_side_takes_looks() {
    let many = shape(
        &format!("M0 0{}", "h1".repeat(50)),
        Some((1.0, "butt", "miter")),
    );
    let reach = Reach::new(&many).unwrap();
    let looks = |most: f64, mut looks: usize| {
        let answer = reach.is_within(&Side { to: RIGHT, most }, &mut looks);
        (answer, looks)
    };
    assert_eq!(looks(60.0, 9), (Some(true), 9));
    assert_eq!(looks(50.0, 9), (Some(true), 7));
    assert_eq!(looks(49.0, 9), (Some(false), 6));
    assert_eq!(looks(50.0, 1), (None, 0));
}

#[test]
fn random_strokes_reach_as_far_as_their_outlines() {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = |below: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % below
    };
    for round in 0..3_000 {
        let mut d = String::from("M12 12");
        for _ in 0..=random(4) {
            let mut n = || random(200) as f64 / 10.0 - 10.0;
            let [a, b, c, e, f, g] = std::array::from_fn(|_| n());
            d += &match random(4) {
                0 => format!("l{a} {b}"),
                1 => format!("c{a} {b} {c} {e} {f} {g}"),
                2 => format!("q{a} {b} {c} {e}"),
                _ => format!(
                    "a{} {} {c} 0 {} {e} {f}",
                    5.0 + a.abs(),
                    5.0 + b.abs(),
                    random(2)
                ),
            };
        }
        if random(2) == 0 {
            d.push('z');
        }
        let (cap, join) = (CAPS[random(3) as usize], JOINS[random(3) as usize]);
        let width = 0.2 + random(30) as f64 / 10.0;
        let style = kurbo::Stroke::new(width)
            .with_caps(cap.1)
            .with_join(join.1)
            .with_miter_limit(MITER_LIMIT);
        let path = scan(&d).unwrap().outline;
        let outline = kurbo::stroke(&path, &style, &StrokeOpts::default(), 1e-4);
        let shape = shape(&d, Some((width, cap.0, join.0)));
        let to = Vec2::from_angle(random(360) as f64);
        // With that direction as the axis.
        let far = |path: &BezPath| (Affine::rotate(-to.atan2()) * path).bounding_box().x1;
        let off = furthest(&shape, to) - far(&outline);
        assert!(
            off.abs() < 2e-3,
            "{round} {off}: {d} {width} {cap:?} {join:?} {to:?}"
        );
        let mut filled = shape;
        filled.stroke = None;
        let off = furthest(&filled, to) - far(&path);
        assert!(off.abs() < 1e-6, "{round} {off}: {d}");
    }
}
