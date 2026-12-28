//! Shapes and transforms as path data. What the text draws is compared with kurbo's own shapes.
use super::*;
use fagent_vector::kurbo::{self, BezPath, Circle, Ellipse, Rect, RoundedRect, Shape as _};

/// The path data of `<element …>` with these attributes.
fn data(element: &str, attributes: &[(&str, &'static str)]) -> Result<Option<String>, String> {
    path_data(element, |name| {
        let mut all = attributes.iter();
        all.find(|(key, _)| *key == name).map(|(_, value)| *value)
    })
}

fn drawn_by(element: &str, attributes: &[(&str, &'static str)]) -> String {
    data(element, attributes).unwrap().unwrap()
}

fn outline(d: &str) -> BezPath {
    scan(d)
        .unwrap_or_else(|error| panic!("{error}: {d}"))
        .outline
}

/// How far the outlines are apart, measured at points along both.
fn distance(a: &BezPath, b: &BezPath) -> f64 {
    let points = |path: &BezPath| -> Vec<Point> {
        let mut points = Vec::new();
        kurbo::flatten(path, 1e-4, |element| points.extend(element.end_point()));
        points
    };
    let away = |points: &[Point], path: &BezPath| {
        let segments: Vec<_> = path.segments().collect();
        let nearest = |point: &Point| {
            let all = segments.iter();
            let all = all.map(|s| kurbo::ParamCurveNearest::nearest(s, *point, 1e-9).distance_sq);
            all.fold(f64::INFINITY, f64::min).sqrt()
        };
        points.iter().map(nearest).fold(0.0, f64::max)
    };
    away(&points(a), b).max(away(&points(b), a))
}

#[test]
fn shapes_become_paths() {
    for (element, attributes, d) in [
        (
            "rect",
            &[
                ("x", "3"),
                ("y", "4.5"),
                ("width", "18"),
                ("height", "15px"),
            ] as &[_],
            "M3 4.5h18v15H3z",
        ),
        (
            "rect",
            &[("width", "24"), ("height", "24")],
            "M0 0h24v24H0z",
        ),
        (
            "rect",
            &[
                ("x", "3"),
                ("y", "3"),
                ("width", "18"),
                ("height", "18"),
                ("rx", "2"),
            ],
            "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-14a2 2 0 0 1-2-2v-14a2 2 0 0 1 2-2z",
        ),
        (
            "circle",
            &[("cx", "12"), ("cy", "12"), ("r", "8")],
            "M20 12a8 8 0 0 1-16 0 8 8 0 0 1 16 0z",
        ),
        // 0.1 + 0.2 is 0.3 here.
        (
            "circle",
            &[("cx", ".1"), ("cy", "0"), ("r", ".2")],
            "M0.3 0a0.2 0.2 0 0 1-0.4 0 0.2 0.2 0 0 1 0.4 0z",
        ),
        (
            "ellipse",
            &[("cx", "-1"), ("rx", "3"), ("ry", "2")],
            "M2 0a3 2 0 0 1-6 0 3 2 0 0 1 6 0z",
        ),
        (
            "line",
            &[("x1", "5"), ("y1", "-1e1"), ("x2", "19")],
            "M5-10 19 0",
        ),
        ("polyline", &[("points", " 1,2 3,4\n 5-6 ")], "M1,2 3,4 5-6"),
        ("polygon", &[("points", "1 2 3 4 5 6")], "M1 2 3 4 5 6z"),
        ("path", &[("d", " m1 1\n\t  2 2 ")], "m1 1 2 2"),
    ] {
        assert_eq!(drawn_by(element, attributes), d, "{element} {attributes:?}");
        outline(d);
    }
}

#[test]
fn round_shapes_lie_where_kurbo_draws_them() {
    let circle = drawn_by("circle", &[("cx", "12"), ("cy", "11"), ("r", "7.3")]);
    let real = Circle::new((12.0, 11.0), 7.3).to_path(1e-6);
    let off = distance(&outline(&circle), &real);
    assert!(off < 3e-3, "{off}");

    let ellipse = drawn_by(
        "ellipse",
        &[("cx", "12"), ("cy", "12"), ("rx", "9.7"), ("ry", "3.1")],
    );
    let real = Ellipse::new((12.0, 12.0), (9.7, 3.1), 0.0).to_path(1e-6);
    let off = distance(&outline(&ellipse), &real);
    assert!(off < 3e-3, "{off}");

    let sides = [("x", "2"), ("y", "4"), ("width", "20"), ("height", "10")];
    let rounded = |radii: &[(&'static str, &'static str)]| {
        outline(&drawn_by("rect", &[&sides, radii].concat()))
    };
    let real = |radius: f64| RoundedRect::new(2.0, 4.0, 22.0, 14.0, radius).to_path(1e-6);
    // One radius counts for both; both end at half the side; a negative one is not there.
    for (radii, radius) in [
        (&[("rx", "3")] as &[_], 3.0),
        (&[("ry", "3")], 3.0),
        (&[("rx", "auto"), ("ry", "3")], 3.0),
        (&[("rx", "-1"), ("ry", "3")], 3.0),
        (&[("rx", "0"), ("ry", "3")], 0.0),
        (&[], 0.0),
        (&[("rx", "5"), ("ry", "99")], 5.0),
    ] {
        let off = distance(&rounded(radii), &real(radius));
        assert!(off < 3e-3, "{radii:?}: {off}");
    }
    // `rx` may be larger than the half height that ends `ry`.
    let wide = rounded(&[("rx", "99")]);
    let real = Ellipse::from_rect(Rect::new(2.0, 4.0, 22.0, 14.0)).to_path(1e-6);
    let off = distance(&wide, &real);
    assert!(off < 6e-3, "{off}");
}

#[test]
fn shapes_without_a_size_are_nothing() {
    for (element, attributes) in [
        ("rect", &[("width", "5")] as &[_]),
        ("rect", &[("width", "5"), ("height", "-5")]),
        ("circle", &[("cx", "5")]),
        ("circle", &[("r", "-5")]),
        ("ellipse", &[("rx", "5"), ("ry", "0")]),
        ("polygon", &[]),
        ("polyline", &[("points", "  ")]),
        ("path", &[]),
        ("path", &[("d", " ")]),
    ] {
        assert_eq!(
            data(element, attributes),
            Ok(None),
            "{element} {attributes:?}"
        );
    }
}

#[test]
fn numbers_with_a_unit_and_points_that_are_none_are_refused() {
    for (element, attributes, message) in [
        (
            "rect",
            &[("width", "100%"), ("height", "5")] as &[_],
            "width=\"100%\" is not supported: write a number without a unit",
        ),
        (
            "circle",
            &[("r", "2em")],
            "r=\"2em\" is not supported: write a number without a unit",
        ),
        (
            "line",
            &[("x1", "")],
            "x1=\"\" is not supported: write a number without a unit",
        ),
        (
            "polygon",
            &[("points", "1 2 3")],
            "points=\"1 2 3\" is invalid: it takes pairs of numbers",
        ),
        // Path data does not get in through here.
        (
            "polyline",
            &[("points", "1 2C3 4 5 6 7 8")],
            "points=\"1 2C3 4 5 6 7 8\" is invalid: it takes pairs of numbers",
        ),
    ] {
        assert_eq!(data(element, attributes).unwrap_err(), message);
    }
}

#[test]
fn numbers_follow_the_grammar_of_path_data() {
    for (text, unit, expected) in [
        (
            "0 -960 960 960",
            "",
            Some(&[0.0, -960.0, 960.0, 960.0] as &[_]),
        ),
        (
            " 1,2 , 3-4+5.5.5 ",
            "",
            Some(&[1.0, 2.0, 3.0, -4.0, 5.5, 0.5]),
        ),
        ("1e2 2E-1", "", Some(&[100.0, 0.2])),
        ("4px, 2", "px", Some(&[4.0, 2.0])),
        ("", "", Some(&[])),
        ("1,,2", "", None),
        ("1,", "", None),
        (",1", "", None),
        ("5.", "", None),
        ("1px", "", None),
        ("2em", "px", None),
        ("inf", "", None),
        ("nan", "", None),
        ("1e999", "", None),
        ("١", "", None),
        ("-", "", None),
        ("+.e", "", None),
    ] {
        assert_eq!(numbers(text, unit).as_deref(), expected, "{text:?}");
    }
}

#[test]
fn transform_lists_apply_from_the_left() {
    let at = Point::new(3.0, 5.0);
    for (list, expected) in [
        ("", at),
        ("none", at),
        ("translate(10)", Point::new(13.0, 5.0)),
        ("translate(10 -5)", Point::new(13.0, 0.0)),
        ("translate(10px,-5px)", Point::new(13.0, 0.0)),
        ("scale(2)", Point::new(6.0, 10.0)),
        ("scale(2, .5)", Point::new(6.0, 2.5)),
        ("rotate(90)", Point::new(-5.0, 3.0)),
        ("rotate(90deg)", Point::new(-5.0, 3.0)),
        ("rotate(90 3 0)", Point::new(-2.0, 0.0)),
        ("skewX(45)", Point::new(8.0, 5.0)),
        ("skewY(45)", Point::new(3.0, 8.0)),
        ("matrix(1 2 3 4 5 6)", Point::new(23.0, 32.0)),
        // First the scale, then the shift around it.
        ("translate(10 0) scale(2)", Point::new(16.0, 10.0)),
        (" scale( 2 ) , translate (10,0)", Point::new(26.0, 10.0)),
    ] {
        let by = transform(list).unwrap_or_else(|| panic!("{list}"));
        assert!((by * at - expected).hypot() < 1e-9, "{list}: {:?}", by * at);
    }
    for list in [
        "translate",
        "translate(",
        "translate()",
        "translate(1 2 3)",
        "translate(50%)",
        "rotate(1 2)",
        "rotate(1rad)",
        "matrix(1 2 3 4 5)",
        "scale(1e999)",
        "scale(1e200) scale(1e200)",
        "turn(5)",
        "scale(2)) scale(2)",
    ] {
        assert_eq!(transform(list), None, "{list}");
    }
}

#[test]
fn a_path_begins_with_an_absolute_move_and_keeps_its_text() {
    let same = |d: &str| placed(d, Affine::IDENTITY, 3);
    for (d, expected) in [
        ("m1 1 2 2", "M1 1l2 2"),
        ("m1,1,2,2 3,3", "M1,1l2,2 3,3"),
        ("m1 1-2-2", "M1 1l-2-2"),
        ("m1 1 2 2m3 3 4 4", "M1 1l2 2m3 3 4 4"),
        ("m 1 1 l 2 2", "M 1 1 l 2 2"),
        ("m1 1L2 2 3 3", "M1 1L2 2 3 3"),
        ("m1 1zm2 2", "M1 1zm2 2"),
        ("M1 1 2 2l3 3", "M1 1 2 2l3 3"),
        ("M1.50 1a2 2 0 012 2", "M1.50 1a2 2 0 012 2"),
    ] {
        assert_eq!(same(d), expected, "{d}");
        assert_eq!(outline(d), outline(expected), "{d}");
    }
}

#[test]
fn a_transform_rounds_only_what_it_changes() {
    let shift = Affine::translate((0.12345, -1.0));
    let double = Affine::scale(2.0);
    let quarter = transform("rotate(90)").unwrap();
    for (d, by, expected) in [
        // Relative coordinates do not know where they are.
        (
            "M1 2.00001l1.00001 1 2 2H9v1zL5 5 6 6",
            shift,
            "M1.123 1l1.00001 1 2 2H9.123v1zL5.123 4 6.123 5",
        ),
        ("m1 1 2 2", shift, "M1.123 0l2 2"),
        (
            "M1 1a2 2 0 012 2S5 5 6 6",
            shift,
            "M1.123 0a2 2 0 012 2S5.123 4 6.123 5",
        ),
        ("m1 1 2 2h1v-1z", double, "M2 2 6 6H8V4z"),
        (
            "M1 1c1 0 2 1 2 2s1 2 2 2",
            double,
            "M2 2C4 2 6 4 6 6S8 10 10 10",
        ),
        ("M1 1q1 0 2 2t2 2", double, "M2 2Q4 2 6 6T10 10"),
        // Lines along an axis are along the other one, and pairs after a move are lines.
        ("M1 2h3v4", quarter, "M-2 1-2 4-6 4"),
    ] {
        assert_eq!(placed(d, by, 3), expected, "{d}");
    }
}

#[test]
fn a_curve_after_an_arc_does_not_mirror_the_curves_that_replace_it() {
    // Absolute, so that a shift replaces it as well, and without.
    for d in [
        "M2 2A5 5 0 0 1 9 9S12 9 12 14",
        "M2 2A5 5 0 0 1 9 9s3 0 3 5 1 1 2 2",
    ] {
        for by in [Affine::translate((1.0, 1.0)), Affine::scale(2.0)] {
            let off = distance(&outline(&placed(d, by, 6)), &(by * outline(d)));
            assert!(off < 1e-4, "{d} {by:?}: {off}");
        }
    }
}

/// All path data of the 14 icons that the painters are tested with.
fn icons() -> Vec<String> {
    let text = include_str!("../../../vector/fixtures/icons.json");
    let icons: Vec<serde_json::Value> = serde_json::from_str(text).unwrap();
    let d = |icon: &serde_json::Value| icon["d"].as_str().unwrap().to_owned();
    icons.iter().map(d).collect()
}

#[test]
fn a_placed_icon_is_the_icon_in_its_place() {
    let icons = icons();
    assert_eq!(icons.len(), 14);
    for list in [
        "translate(3.3333 -1.1111)",
        "scale(1.7)",
        "scale(-1 1)",
        "rotate(30 12 12)",
        "matrix(.7 .2 -.4 1.3 5 6)",
        "skewX(20) translate(1 2)",
    ] {
        let by = transform(list).unwrap();
        for d in &icons {
            let placed = placed(d, by, 4);
            let (actual, expected) = (outline(&placed), by * outline(d));
            let (actual, expected) = (actual.elements(), expected.elements());
            assert_eq!(actual.len(), expected.len(), "{list}: {placed}");
            for (actual, expected) in actual.iter().zip(expected) {
                let [actual, expected] = [actual, expected].map(points);
                assert_eq!(actual.len(), expected.len(), "{list}: {placed}");
                for (actual, expected) in actual.iter().zip(expected) {
                    // Half a step per coordinate; a mirrored control point adds up three of them.
                    let off = (*actual - expected).hypot();
                    assert!(off < 3e-4, "{list}: {off} in {placed}");
                }
            }
        }
    }
}

fn points(element: &PathEl) -> Vec<Point> {
    match *element {
        PathEl::MoveTo(a) | PathEl::LineTo(a) => vec![a],
        PathEl::QuadTo(a, b) => vec![a, b],
        PathEl::CurveTo(a, b, c) => vec![a, b, c],
        PathEl::ClosePath => vec![],
    }
}

#[test]
fn decimals_are_as_fine_as_the_rule_and_no_finer() {
    for (longest, expected) in [
        (1.0, 4),
        (16.0, 3),
        (24.0, 3),
        (100.0, 2),
        (960.0, 2),
        (1024.0, 1),
        (10_000.0, 0),
        (100_000.0, 0),
        (1e-30, 12),
    ] {
        assert_eq!(decimals(longest), expected, "{longest}");
    }
    assert_eq!(rounded(-0.0001, 3).to_string(), "0");
}

#[test]
fn a_stroke_keeps_its_shape_only_under_an_even_scale() {
    for (list, expected) in [
        ("", Some(1.0)),
        ("translate(5 5)", Some(1.0)),
        ("scale(2)", Some(2.0)),
        ("scale(-2 2)", Some(2.0)),
        ("rotate(33) scale(.5)", Some(0.5)),
        ("matrix(.7071 -.7071 .7071 .7071 0 0)", Some(1.0)),
        ("scale(1 2)", None),
        ("skewX(10)", None),
        ("scale(1 2) rotate(45)", None),
    ] {
        let scale = even_scale(transform(list).unwrap());
        assert_eq!(scale.is_some(), expected.is_some(), "{list}");
        let off = scale.unwrap_or(0.0) - expected.unwrap_or(0.0);
        assert!(off.abs() < 1e-3, "{list}: {scale:?}");
    }
}

#[test]
fn lines_have_no_area() {
    for (d, expected) in [
        ("M3 3L9 9", false),
        ("M3 3h9H1z", false),
        ("M1 1C2 2 3 3 9 9z", false),
        ("M5 5h0", false),
        ("M5 5", false),
        ("M1 1L5 5L5 5.001", false),
        ("M1 1L5 5L5 6", true),
        ("M1 1C1 5 5 5 5 1", true),
    ] {
        assert_eq!(has_area(outline(d).elements(), 2.4e-3), expected, "{d}");
    }
}

#[test]
fn a_miter_limit_matters_where_kurbo_draws_another_stroke() {
    let stroked = |path: &BezPath, limit: f64| {
        let stroke = kurbo::Stroke::new(1.0)
            .with_caps(kurbo::Cap::Butt)
            .with_join(kurbo::Join::Miter)
            .with_miter_limit(limit);
        kurbo::stroke(path, &stroke, &kurbo::StrokeOpts::default(), 1e-3)
    };
    let mut differ = 0;
    for degrees in (5..180).step_by(5) {
        for closed in ["", "z"] {
            // The corner is at the origin.
            let (sin, cos) = f64::from(degrees).to_radians().sin_cos();
            let (x, y) = (cos * 9.0, sin * 9.0);
            let middle = outline(&format!("M9 0L0 0L{x:.9} {y:.9}{closed}"));
            for limit in [1.0, 2.0, 4.0, 10.0, 30.0] {
                let expected = stroked(&middle, limit) != stroked(&middle, 4.0);
                let actual = is_cut_elsewhere(middle.elements(), limit);
                assert_eq!(actual, expected, "{degrees}° {closed} {limit}");
                differ += usize::from(actual);
            }
        }
    }
    assert!(differ > 20, "{differ}");
    // The corner where a closed path begins, and none in a curve.
    let at_start = outline("M0 0L9 1L9-1z");
    assert!(is_cut_elsewhere(at_start.elements(), 30.0));
    let smooth = outline("M20 12a8 8 0 0 1-16 0 8 8 0 0 1 16 0z");
    assert!(!is_cut_elsewhere(smooth.elements(), 30.0));
}

#[test]
fn a_message_quotes_twenty_characters() {
    assert_eq!(quoted("red"), "\"red\"");
    assert_eq!(quoted(&"é".repeat(21)), format!("\"{}…\"", "é".repeat(20)));
    assert_eq!(quoted("a\"\n"), "\"a\\\"\\n\"");
}
