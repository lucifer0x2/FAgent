//! The marks of each style. The numbers are what Chromium 156 draws for the same CSS.
use super::*;
use serde_json::{json, Value};

fn decoration(look: Value) -> SceneDecoration {
    let mut d = json!({"line":"underline","offset":1,"thickness":2});
    let look = look.as_object().unwrap().clone();
    d.as_object_mut().unwrap().extend(look);
    serde_json::from_value(d).unwrap()
}

fn line(width: f64, gaps: Value) -> TextLine {
    serde_json::from_value(json!({"text":"","x":0,"y":0,"width":width,"gaps":gaps})).unwrap()
}

/// Under a line of `width` px that begins at (10, 20).
fn drawn(look: Value, width: f64, gaps: Value) -> Vec<Mark> {
    in_scene(&decoration(look), &line(width, gaps), 10.0, 20.0)
}

/// Under a line whose baseline begins there.
fn in_scene(d: &SceneDecoration, line: &TextLine, x: f64, y: f64) -> Vec<Mark> {
    marks(d, line, 1, x, scene_top(d, y))
}

/// Left, right, top and bottom of rects.
fn rects(marks: &[Mark]) -> Vec<[f64; 4]> {
    let rect = |mark: &Mark| match mark {
        Mark::Rect(r) => [r.x0, r.x1, r.y0, r.y1],
        other => panic!("{other:?}"),
    };
    marks.iter().map(rect).collect()
}

#[test]
fn a_solid_line_is_whole_and_starts_at_a_whole_pixel() {
    let whole = drawn(json!({}), 50.0, json!([]));
    assert_eq!(rects(&whole), [[10.0, 60.0, 21.0, 23.0]]);
    let line = line(50.0, json!([]));
    let at = |y| {
        let d = decoration(json!({"offset":1.2}));
        rects(&in_scene(&d, &line, 0.0, y))[0][2]
    };
    assert_eq!((at(20.0), at(20.3), at(20.31)), (21.0, 22.0, 22.0));
}

#[test]
fn a_double_line_has_a_pixel_between_its_two() {
    let two = rects(&drawn(json!({"style":"double"}), 50.0, json!([])));
    assert_eq!(two, [[10.0, 60.0, 21.0, 23.0], [10.0, 60.0, 24.0, 26.0]]);
}

#[test]
fn dashes_begin_and_end_the_line() {
    // Chromium at 222.484 px: 23 dashes of 6 px, and 25 of 6 px for 3 px of thickness.
    for (thickness, on, count, gap) in [(2, 6.0, 23, 3.84), (3, 6.0, 25, 3.02), (4, 8.0, 19, 3.92)]
    {
        let look = json!({"style":"dashed","thickness":thickness});
        let dashes = rects(&drawn(look, 222.484, json!([])));
        assert_eq!(dashes.len(), count);
        assert!(dashes.iter().all(|d| (d[1] - d[0] - on).abs() < 1e-3));
        assert!(
            (dashes[1][0] - dashes[0][1] - gap).abs() < 0.01,
            "{dashes:?}"
        );
        assert_eq!(dashes[0][0], 10.0);
        assert!((dashes[count - 1][1] - 232.484).abs() < 1e-3);
    }
    // Without room for a gap it is solid.
    assert_eq!(
        rects(&drawn(json!({"style":"dashed"}), 12.0, json!([]))).len(),
        1
    );
    let dashes = rects(&drawn(json!({"style":"dashed"}), 13.0, json!([])));
    assert_eq!(dashes[1][0] - dashes[0][1], 1.0);
}

#[test]
fn small_dots_are_square_and_others_round() {
    for (thickness, count) in [(1, 111), (2, 56), (3, 37)] {
        let look = json!({"style":"dotted","thickness":thickness});
        assert_eq!(
            rects(&drawn(look, 222.0, json!([]))).len(),
            count,
            "{thickness}"
        );
    }
    for (thickness, count) in [(4, 28), (5, 23), (10, 12)] {
        let dots = drawn(
            json!({"style":"dotted","thickness":thickness}),
            222.0,
            json!([]),
        );
        assert_eq!(dots.len(), count, "{thickness}");
        let half = f64::from(thickness) / 2.0;
        let Mark::Dot { center, radius, .. } = &dots[0] else {
            panic!("{dots:?}");
        };
        assert_eq!(
            (*center, *radius),
            (Point::new(10.0 + half, 21.0 + half), half)
        );
        let area = dots[0].outline().area().abs();
        assert!(
            (area / (half * half) - std::f64::consts::PI).abs() < 0.01,
            "{area}"
        );
        let last = dots[count - 1].outline().bounding_box();
        assert!((last.x1 - 232.0).abs() < 0.01);
    }
}

#[test]
fn a_wave_goes_down_first_and_comes_back_after_two_steps() {
    let look = json!({"style":"wavy"});
    let waves = drawn(look.clone(), 220.0, json!([]));
    let [Mark::Wave { path, width }] = &waves[..] else {
        panic!("{waves:?}");
    };
    assert_eq!(*width, 2.0);
    // The steps are 5.5 px, and the middle is 2 + 1 + ½ px below the top.
    assert_eq!(path.elements().len(), 21);
    let at = |x: f64| {
        let around = Rect::new(x - 0.05, 0.0, x + 0.05, 99.0);
        let points = path
            .segments()
            .flat_map(|s| (0..=400).map(move |t| s.eval(f64::from(t) / 400.0)));
        let near: Vec<f64> = points
            .filter(|p| around.contains(*p))
            .map(|p| p.y)
            .collect();
        near.iter().sum::<f64>() / near.len() as f64
    };
    assert!((at(10.0 + 5.5) - 24.5).abs() < 0.1 && (at(10.0 + 11.0) - 24.5).abs() < 0.1);
    let (low, high) = (at(10.0 + 2.6), at(10.0 + 8.4));
    assert!(
        (low - 26.66).abs() < 0.05 && (high - 22.34).abs() < 0.05,
        "{low} {high}"
    );

    let d = decoration(look);
    let (top, bottom) = d.covers();
    let ink = waves[0].outline().bounding_box();
    assert!((ink.y0 - 21.0 - f64::from(top)).abs() < 0.02, "{ink:?}");
    assert!((ink.y1 - 21.0 - f64::from(bottom)).abs() < 0.02, "{ink:?}");
}

#[test]
fn every_style_leaves_out_the_gaps_and_nothing_else() {
    let gaps = json!([[0, 7.5], [40, 52], [96, 100]]);
    for style in ["solid", "double", "dotted", "dashed", "wavy"] {
        for thickness in [1.0, 2.0, 5.0] {
            let look = json!({"style":style,"thickness":thickness});
            let whole = drawn(look.clone(), 100.0, json!([]));
            let rest = drawn(look, 100.0, gaps.clone());
            // A wave is cut across itself.
            let slant = if style == "wavy" {
                thickness / 2.0
            } else {
                0.0
            };
            let covers = |marks: &[Mark], x: f64| {
                let paths = marks.iter().map(Mark::outline);
                let column = |path: Cow<BezPath>| {
                    (0..400).any(|y| path.contains(Point::new(x, 19.0 + f64::from(y) / 10.0)))
                };
                paths.into_iter().any(column)
            };
            for step in 0..200 {
                let x = 10.0 + 0.25 + f64::from(step) / 2.0;
                let inside = |by: f64| {
                    [(0.0, 7.5), (40.0, 52.0), (96.0, 100.0)]
                        .iter()
                        .any(|(from, to)| x - 10.0 > from + by && x - 10.0 < to - by)
                };
                if inside(slant) {
                    assert!(!covers(&rest, x), "{style} {thickness} at {x}");
                } else if !inside(-slant) {
                    assert_eq!(
                        covers(&rest, x),
                        covers(&whole, x),
                        "{style} {thickness} at {x}"
                    );
                }
            }
        }
    }
}

#[test]
fn an_endless_line_is_solid() {
    for style in ["dotted", "dashed", "wavy"] {
        let marks = drawn(json!({"style":style,"thickness":0.5}), 60_000.0, json!([]));
        assert_eq!(rects(&marks).len(), 1, "{style}");
        assert!(drawn(json!({"style":style,"thickness":8}), 60_000.0, json!([])).len() <= 4096);
    }
}

#[test]
fn nothing_is_drawn_beyond_its_extent() {
    for style in ["solid", "double", "dotted", "dashed", "wavy"] {
        for (thickness, offset) in [(1.0, 1.0), (3.5, -7.3), (20.0, 12.5)] {
            let d = decoration(json!({"style":style,"thickness":thickness,"offset":offset}));
            let line = line(77.7, json!([[20, 31]]));
            let extent = extent(&d, &line) + kurbo::Vec2::new(10.0, 20.4);
            for mark in in_scene(&d, &line, 10.0, 20.4) {
                let ink = mark.outline().bounding_box();
                assert_eq!(extent.union(ink), extent, "{style} {thickness}: {ink:?}");
            }
        }
    }
}

/// Plans and export bands reckon with this area; a picture alone would not show it too small.
#[test]
fn the_room_of_a_text_holds_a_line_far_from_it() {
    for (style, offset) in [("dashed", 150.0), ("wavy", -200.0)] {
        let node = json!({"id":"t","parentId":null,"kind":"text","fontId":"f","fontSize":16,
            "bounds":{"x":5,"y":7,"width":60,"height":24},"lineHeight":24,"assetId":null,
            "lines":[{"text":"a","x":0,"y":18,"width":60}],"fit":"contain","opacity":1,
            "clip":false,"radius":0,"crop":null,"fill":"#000",
            "decoration":{"line":"underline","style":style,"offset":offset,"thickness":3}});
        let node: SceneNode = serde_json::from_value(node).unwrap();
        for mark in of_line(&node, &node.lines[0], Placement::SCENE, None) {
            let ink = mark.outline().bounding_box();
            for area in [crate::direct::ink(&node), crate::direct::room(&node)] {
                assert_eq!(area.union(ink), area, "{style}: {ink:?}");
            }
        }
    }
}

/// Against the real sides of the stroke, and against what `kurbo::stroke` covers.
#[test]
fn the_band_of_a_wave_is_as_wide_as_its_line_all_along() {
    use kurbo::ParamCurveNearest;
    for thickness in [0.01, 0.34, 0.99, 1.0, 1.6, 2.0, 3.5, 8.0, 50.0, 1000.0] {
        let look = json!({"style":"wavy","thickness":thickness});
        let long = 7.3 * f64::from(decoration(look.clone()).wave().step);
        let gaps = json!([[0.3 * long, 0.35 * long]]);
        for mark in drawn(look, long, gaps) {
            let Mark::Wave { path, width } = &mark else {
                panic!("{mark:?}");
            };
            let outline = mark.outline();
            let mut most: f64 = 0.0;
            for side in outline.segments() {
                for i in 0..=10 {
                    let at = side.eval(f64::from(i) / 10.0);
                    let near = |s: kurbo::PathSeg| s.nearest(at, 1e-9).distance_sq;
                    let from = path.segments().map(near).fold(f64::INFINITY, f64::min);
                    most = most.max((from.sqrt() - width / 2.0) / width);
                }
            }
            let style = kurbo::Stroke::new(*width).with_caps(kurbo::Cap::Butt);
            let known = kurbo::stroke(path, &style, &Default::default(), width / 1e4);
            let area = (outline.area().abs() / known.area().abs() - 1.0).abs();
            assert!(most < 1e-3 && area < 1e-3, "{thickness}: {most} {area}");
        }
    }
}

#[test]
fn a_text_of_many_lines_does_not_get_all_dots_that_nobody_can_tell_apart() {
    let line = line(80.0, json!([]));
    let count = |style: &str, thickness: f64, lines: usize| {
        let d = decoration(json!({"style":style,"thickness":thickness}));
        marks(&d, &line, lines, 0.0, 0.0).len()
    };
    for style in ["dotted", "dashed"] {
        assert!(count(style, 0.01, 1) > 1000, "{style}");
        assert_eq!(count(style, 0.01, 2000), 1, "{style}");
        // Those that can be seen are the same in every text of a usual size.
        assert!(count(style, 0.4, 200) > 30, "{style}");
        assert_eq!(count(style, 0.5, 10_000), count(style, 0.5, 1), "{style}");
    }
    assert!(!matches!(
        marks(
            &decoration(json!({"style":"wavy","thickness":0.01})),
            &line,
            2000,
            0.0,
            0.0
        )[..],
        [Mark::Rect(_)]
    ));
}

/// Tracking makes lines of a few letters as long as pages. What follows the budget of a text is solid.
#[test]
fn all_marks_of_a_text_are_within_its_budget() {
    let looks = [
        ("dotted", 1.0, 1),
        ("dotted", 4.0, 1),
        ("dashed", 1.0, 1),
        ("dashed", 4.0, 1),
        ("wavy", 1.0, 8),
        ("wavy", 4.0, 8),
    ];
    for (style, thickness, weight) in looks {
        let d = decoration(json!({"style":style,"thickness":thickness}));
        let count = |width: f64, lines: usize| {
            let marks = marks(&d, &line(width, json!([])), lines, 0.0, 0.0);
            match &marks[..] {
                [Mark::Wave { path, .. }] => path.elements().len() - 1,
                marks => marks.len(),
            }
        };
        assert_eq!(count(8000.0, 7200), 1, "{style} {thickness}");
        for lines in [1, 300, 7200] {
            for width in [100.0, 512.0, 4000.0] {
                let all = count(width, lines) * lines * weight;
                assert!(all <= 1 << 20, "{style} {thickness} {width} {lines}: {all}");
            }
        }
        // The longest text there is, in lines of 80 letters.
        assert!(count(640.0, 820) > 30, "{style} {thickness}");
    }
}

/// Of a scene that was made elsewhere.
#[test]
fn gaps_beyond_the_line_do_not_make_it_longer() {
    for style in ["solid", "double", "dotted", "dashed", "wavy"] {
        for gaps in [
            json!([[60, 60]]),
            json!([[4, 5], [1e7, 1e7]]),
            json!([[0, 1e-30], [2e-30, 9]]),
        ] {
            let d = decoration(json!({"style":style}));
            let line = line(10.0, gaps);
            let extent = extent(&d, &line);
            for mark in marks(&d, &line, 1, 0.0, 1.0) {
                let outline = mark.outline();
                if outline.is_empty() {
                    continue;
                }
                let ink = outline.bounding_box();
                assert_eq!(extent.union(ink), extent, "{style}: {ink:?}");
                assert!(ink.is_finite(), "{style}: {ink:?}");
            }
        }
    }
}
