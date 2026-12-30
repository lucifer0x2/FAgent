//! Cases of direct drawing that reviews found: texts that overlap themselves, boxes that meet near
//! a corner, wide blurs of uneven boxes, thousands of parts on one spot.
use crate::direct_random_tests::resources;
use crate::direct_tests::{assert_alike, card, child, grounded, pair, worst, Pair};
use crate::tests::node;
use crate::{encode_prepared, pixmap_source, EncodeOptions, Prepared, Resources};
use serde_json::{json, Value};
use std::time::Instant;
use vello_common::kurbo::{Affine, Rect};
use vello_common::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext};

/// A text whose lines start `lines` apart, at `at` in the card.
fn text(at: [f32; 2], size: f32, spacing: f32, lines: f32, look: Value) -> Vec<Value> {
    let line = |i: usize, text: &str| {
        json!({"text": text, "x": 0, "width": size * 5.0,
        "y": size + lines * i as f32})
    };
    let mut all = json!({"fill": "#000000", "fontId": "noto", "fontSize": size,
        "lineHeight": size * 1.3, "letterSpacing": spacing,
        "lines": [line(0, "Minimum"), line(1, "MMWWMM")]});
    for (key, value) in look.as_object().unwrap() {
        all[key] = value.clone();
    }
    let bounds = [at[0], at[1], size * 5.0, size * 2.6];
    vec![card(0.0), node("t", Some("card"), "text", bounds, all)]
}

fn most(pair: &Pair) -> usize {
    (0..256).rev().find(|&i| pair.apart[i] > 0).unwrap()
}

#[test]
fn a_text_over_itself_is_cut_as_one() {
    let mut resources = resources();
    let cases = [
        // Letters over each other, at the left edge and at the lower one.
        (
            "spacing, upright",
            text([6.0, 40.0], 30.0, -14.0, 39.0, json!({})),
        ),
        (
            "spacing, level",
            text([40.0, 88.0], 30.0, -14.0, 39.0, json!({})),
        ),
        // Lines over each other.
        (
            "lines, upright",
            text([6.0, 40.0], 30.0, 0.0, 5.0, json!({})),
        ),
        (
            "lines, level",
            text([40.0, 112.0], 30.0, 0.0, 4.0, json!({})),
        ),
        // An underline through its letters.
        (
            "underline",
            text(
                [6.0, 40.0],
                30.0,
                0.0,
                39.0,
                json!({"decoration": {"line": "underline", "offset": -8, "thickness": 6}}),
            ),
        ),
    ];
    for (name, nodes) in cases {
        // Larger, the lower edge is out of view.
        for scale in [0.7, 1.0, 1.6] {
            let pair = worst(&nodes, scale, &mut resources);
            assert_alike(&format!("{name} at {scale}"), &pair);
        }
    }
}

/// A stroke that is strong only where the clip's edge crosses it counts as strong: its mean says
/// next to nothing.
#[test]
fn a_painted_stroke_is_as_strong_as_its_strongest_part() {
    let stops = [
        [json!(0), json!("#ffffff00")],
        [json!(0.17), json!("#ffffff00")],
        [json!(0.19), json!("#ffffff")],
        [json!(0.21), json!("#ffffff")],
        [json!(0.23), json!("#ffffff00")],
        [json!(1), json!("#ffffff00")],
    ];
    let mean = "#ffffff0a";
    let look = json!({"fill": "#000000", "stroke": {"color": [mean, mean, mean, mean],
        "paint": {"type": "linear", "angle": 90, "stops": stops}, "width": [40, 40, 40, 40],
        "align": "inside"}});
    let nodes = [card(0.0), child("b", [-20.0, 20.0, 100.0, 80.0], look)];
    let pair = worst(&nodes, 1.0, &mut Resources::new());
    assert_alike("painted stroke", &pair);
    assert_eq!(pair.direct.layers, pair.layered.layers);
}

/// Ordinary letters stand apart where the edge cuts them.
#[test]
fn an_ordinary_text_over_an_edge_needs_no_layer() {
    let mut resources = resources();
    for (name, at) in [("upright", [6.0, 40.0]), ("level", [40.0, 118.0])] {
        for scale in [0.7, 1.0, 1.6] {
            let pair = worst(&text(at, 30.0, 0.0, 39.0, json!({})), scale, &mut resources);
            assert_alike(&format!("{name} at {scale}"), &pair);
            assert_eq!(
                (pair.layered.layers, pair.direct.layers),
                (1, 0),
                "{name} at {scale}"
            );
            assert!(pair.direct.cuts > 0);
        }
    }
}

/// Two black boxes across the left edge of a white clip, meeting at every place near its corner.
#[test]
fn boxes_that_meet_near_a_corner_look_alike() {
    let mut far = 0;
    for step in 0..32 {
        let y = 10.25 + 0.125 * step as f32;
        let look = || json!({"fill": "#000000"});
        let nodes = vec![
            node(
                "card",
                None,
                "frame",
                [10.5, 10.25, 200.0, 120.0],
                json!({"fill": "#ffffff", "clip": true}),
            ),
            child("upper", [2.0, 2.0, 60.0, y - 2.0], look()),
            child("lower", [2.0, y, 60.0, 50.0], look()),
        ];
        let pair = pair(nodes, Affine::IDENTITY, &mut Resources::new());
        far = far.max(most(&pair));
        assert!(most(&pair) <= 8, "meeting at {y}: {}", most(&pair));
    }
    println!("boxes that meet: {far} of 255 at most");
}

/// What a Gaussian leaves of a box with corners of `radii` at (x, y), in the box's own places.
fn blurred(size: (f64, f64), radii: [f64; 4], sigma: f64, (x, y): (f64, f64)) -> f64 {
    let (w, h) = size;
    let [top_left, top_right, bottom_right, bottom_left] = radii;
    let inset = |r: f64, from: f64| {
        let d = (r - from).max(0.0);
        r - (r * r - d * d).max(0.0).sqrt()
    };
    // The normal distribution's integral, to 1e-7 or so by its series in steps.
    let phi = |t: f64| {
        let steps = 200;
        let (from, width) = (-8.0_f64, t.clamp(-8.0, 8.0) + 8.0);
        let dt = width / f64::from(steps);
        let bell = |i: i32| (-(from + (f64::from(i) + 0.5) * dt).powi(2) / 2.0).exp();
        (0..steps).map(bell).sum::<f64>() * dt / (2.0 * std::f64::consts::PI).sqrt()
    };
    let rows = 400;
    let dy = h / f64::from(rows);
    let row = |i: i32| {
        let v = (f64::from(i) + 0.5) * dy;
        let left = inset(top_left, v).max(inset(bottom_left, h - v));
        let right = w - inset(top_right, v).max(inset(bottom_right, h - v));
        let weight = (-(v - y).powi(2) / (2.0 * sigma * sigma)).exp();
        weight * (phi((right - x) / sigma) - phi((left - x) / sigma)).max(0.0)
    };
    (0..rows).map(row).sum::<f64>() * dy / (sigma * (2.0 * std::f64::consts::PI).sqrt())
}

/// Far zoomed in a blur has no filter, and Vello computes one for a single radius only.
#[test]
fn a_wide_shadow_has_the_corners_of_its_box() {
    let cases = [
        (
            (900.0, 900.0),
            [800.0, 0.0, 0.0, 0.0],
            64.0,
            vec![
                (200.0, 200.0),
                (60.0, 120.0),
                (230.0, 230.0),
                (320.0, 100.0),
                (-20.0, 700.0),
                (880.0, -20.0),
                (800.0, -6.0),
                (-6.0, 800.0),
            ],
        ),
        (
            (400.0, 300.0),
            [24.0, 24.0, 0.0, 0.0],
            64.0,
            vec![
                (-4.0, -4.0),
                (404.0, -4.0),
                (404.0, 304.0),
                (-20.0, 150.0),
                (200.0, -10.0),
                (-10.0, 310.0),
            ],
        ),
        (
            (400.0, 300.0),
            [150.0, 0.0, 150.0, 0.0],
            100.0,
            vec![
                (10.0, 10.0),
                (404.0, -4.0),
                (390.0, 290.0),
                (-4.0, 304.0),
                (200.0, -6.0),
                (-6.0, 150.0),
                (200.0, -10.0),
            ],
        ),
    ];
    for (size, radii, blur, places) in cases {
        let look = json!({"fill": "transparent", "radius": radii, "shadow": [
            {"x": 0, "y": 0, "blur": blur, "spread": 0, "color": "#000000"}]});
        let bounds = [0.0, 0.0, size.0 as f32, size.1 as f32];
        let nodes = vec![node("a", None, "rectangle", bounds, look)];
        for (x, y) in places {
            // The place is in the middle of a small view, inside a pixel.
            let camera =
                Affine::translate((20.5 - 16.0 * x, 20.5 - 16.0 * y)) * Affine::scale(16.0);
            let scene = grounded(nodes.clone());
            let prepared = Prepared::new(&scene);
            let options = EncodeOptions {
                viewport: Some(Rect::new(0.0, 0.0, 41.0, 41.0)),
                widest_blur: 400.0,
                ..EncodeOptions::default()
            };
            let mut context = RenderContext::new(41, 41);
            let mut resources = Resources::new();
            encode_prepared(
                &mut context,
                &scene,
                &prepared,
                &mut resources,
                camera,
                options,
            );
            context.flush();
            let mut pixmap = Pixmap::new(41, 41);
            context.render(&mut pixmap, &mut vello_cpu::Resources::new());
            let pixels = pixmap.take_rgba8(ImageAlphaType::Alpha);
            // No seam: from pixel to pixel it changes by next to nothing.
            let at = |x: usize, y: usize| i16::from(pixels[(y * 41 + x) * 4]);
            let steps = (0..40 * 40).map(|i| {
                let (x, y) = (i % 40, i / 40);
                (at(x, y) - at(x + 1, y))
                    .abs()
                    .max((at(x, y) - at(x, y + 1)).abs())
            });
            let step = steps.max().unwrap();
            assert!(step <= 2, "{radii:?} at {x}, {y}: a step of {step}");
            let shown = 255.0 - f64::from(pixels[(20 * 41 + 20) * 4]);
            let real = 255.0 * blurred(size, radii, blur / 2.0, (x, y));
            println!("{radii:?}, blur {blur} at {x}, {y}: {shown} of {real:.0}");
            assert!(
                (shown - real).abs() <= 24.0,
                "{radii:?} at {x}, {y}: {shown}, not {real:.0}"
            );
        }
    }
}

/// How long the plan of `nodes` takes, which is made while the UI waits, in ms.
fn planned(nodes: Vec<Value>) -> f64 {
    let camera = Affine::translate((7.3, 5.6)) * Affine::scale(1.37);
    let mut resources = resources();
    let scene = grounded(nodes);
    let prepared = Prepared::new(&scene);
    let options = EncodeOptions {
        // Nothing of it is in view, so the plan is all there is to do.
        viewport: Some(Rect::new(-9.0e6, -9.0e6, -8.9e6, -8.9e6)),
        direct: true,
        ..EncodeOptions::default()
    };
    let mut context = RenderContext::new(8, 8);
    let start = Instant::now();
    encode_prepared(
        &mut context,
        &scene,
        &prepared,
        &mut resources,
        camera,
        options,
    );
    start.elapsed().as_secs_f64() * 1e3
}

/// `count` parts where they are hard to tell apart.
fn crowds(count: usize) -> Vec<(&'static str, Vec<Value>)> {
    let spot = |look: Value| -> Vec<Value> {
        let kid = |i: usize| child(&format!("c{i}"), [150.0, 40.0, 120.0, 60.0], look.clone());
        std::iter::once(card(0.0))
            .chain((0..count).map(kid))
            .collect()
    };
    let shadow = json!([{"x": 0, "y": 2, "blur": 12, "color": "#0000000a"}]);
    let list = |look: Value| -> Vec<Value> {
        let kid = |i: usize| {
            let at = [150.0, 20.0 + 0.03 * i as f32, 120.0, 0.5];
            child(&format!("c{i}"), at, look.clone())
        };
        std::iter::once(card(0.0))
            .chain((0..count).map(kid))
            .collect()
    };
    // Clips in clips in clips, all of them over the edge of the next.
    let nest = |look: Value| -> Vec<Value> {
        let mut nodes = vec![card(0.0)];
        for i in 0..100 {
            let parent = if i == 0 {
                "card".into()
            } else {
                format!("n{}", i - 1)
            };
            let look = json!({"clip": true, "fill": "#00000003"});
            let at = [100.0 + i as f32, 40.0, 200.0, 60.0];
            nodes.push(node(&format!("n{i}"), Some(&parent), "frame", at, look));
        }
        nodes.extend((0..count).map(|i| {
            let at = [150.0, 40.0, 220.0, 60.0];
            node(&format!("c{i}"), Some("n99"), "rectangle", at, look.clone())
        }));
        nodes
    };
    // Each clip is fine on its own.
    let clips = |step: f32| -> Vec<Value> {
        let pair = |i: usize| {
            let at = step * i as f32;
            let look = json!({"clip": true, "fill": "transparent"});
            let id = format!("n{i}");
            let clip = node(
                &id,
                None,
                "frame",
                [20.0 + at, 20.0 + at, 200.0, 120.0],
                look,
            );
            let look = json!({"fill": "#00000009"});
            let at = [150.0 + at, 40.0 + at, 120.0, 60.0];
            [
                clip,
                node(&format!("c{i}"), Some(&id), "rectangle", at, look),
            ]
        };
        (0..count).flat_map(pair).collect()
    };
    // Each line is another one, so none is shaped yet.
    let texts = || -> Vec<Value> {
        let line = |i: usize| {
            let text = format!("Line {i} of many over the edge");
            let look = json!({"fill": "#000000", "fontId": "noto", "fontSize": 10,
                "lineHeight": 13, "lines": [{"text": text, "x": 0, "y": 10, "width": 130}]});
            let at = [150.0, 20.0 + 0.03 * i as f32, 130.0, 13.0];
            node(&format!("t{i}"), Some("card"), "text", at, look)
        };
        std::iter::once(card(0.0))
            .chain((0..count).map(line))
            .collect()
    };
    let faint = json!({"fill": "#00000001"});
    vec![
        ("clips on one spot", clips(0.0)),
        ("clips along a diagonal", clips(0.04)),
        ("texts over an edge", texts()),
        ("fills on one spot", spot(faint.clone())),
        ("opaque fills on one spot", spot(json!({"fill": "#ffffff"}))),
        (
            "shadows on one spot",
            spot(json!({"fill": "#ffffff", "shadow": shadow})),
        ),
        ("a list of close rows", list(faint.clone())),
        (
            "shadows of close rows",
            list(json!({"fill": "#ffffff", "shadow": shadow})),
        ),
        ("clips in clips", nest(faint)),
    ]
}

/// Finding out what adds up must not take longer than drawing the layers it saves.
#[test]
fn thousands_of_parts_on_one_spot_are_planned_in_no_time() {
    /// For machines with other work and builds without optimizations.
    const LIMIT: f64 = if cfg!(debug_assertions) {
        3000.0
    } else {
        150.0
    };
    for (name, nodes) in crowds(4000) {
        let took = planned(nodes);
        println!("{name}: planned in {took:.1} ms");
        assert!(took < LIMIT, "{name}: {took:.0} ms");
    }
}

#[test]
fn many_parts_on_one_spot_look_alike() {
    for (name, nodes) in crowds(150) {
        let camera = Affine::translate((7.3, 5.6)) * Affine::scale(1.37);
        let pair = pair(nodes, camera, &mut resources());
        assert!(most(&pair) <= 8, "{name}: {}", most(&pair));
    }
}

/// Many parts that are faint by the opacity of their node, or of one around it, round in the same
/// direction as those that are by their fill.
#[test]
fn faint_nodes_on_one_spot_add_up() {
    let mut resources = resources();
    let spot = |i: usize| {
        [
            60.0 - i as f32,
            60.0 - i as f32,
            40.0 + 2.0 * i as f32,
            30.0,
        ]
    };
    let text = json!({"fill": "#8d22ca", "fontId": "noto", "fontSize": 60, "lineHeight": 70,
        "opacity": 0.01, "lines": [{"text": "MMM", "x": 0, "y": 40, "width": 100}]});
    let image = json!({"assetId": "white", "fit": "fill", "opacity": 0.01});
    let fill = json!({"fill": "#8d22ca", "opacity": 0.01});
    let stroke = json!({"fill": "transparent", "opacity": 0.01, "stroke": {"align": "inside",
        "color": ["#8d22ca", "#8d22ca", "#8d22ca", "#8d22ca"], "width": [9, 9, 9, 9]}});
    let vector = json!({"opacity": 0.01, "vector": {"viewBox": [0, 0, 24, 24],
        "fill": "#8d22ca", "parts": [{"d": "M0 0h24v24H0z"}]}});
    let kinds = [
        ("rectangle", fill.clone()),
        ("rectangle", stroke),
        ("text", text),
        ("image", image),
        ("vector", vector),
    ];
    let mut designs: Vec<(String, Vec<Value>)> = Vec::new();
    for (kind, look) in kinds {
        let one = |i: usize| node(&format!("n{i}"), Some("card"), kind, spot(i), look.clone());
        designs.push((format!("{kind} {look}"), (0..30).map(one).collect()));
    }
    // It goes on to the only child, without a layer.
    let inherited = (0..30).flat_map(|i| {
        let group = json!({"fill": "transparent", "opacity": 0.01});
        let (id, inner) = (format!("g{i}"), json!({"fill": "#8d22ca"}));
        [
            node(&id, Some("card"), "frame", spot(i), group),
            node(&format!("n{i}"), Some(&id), "rectangle", spot(i), inner),
        ]
    });
    designs.push(("inherited".into(), inherited.collect()));
    for (name, parts) in designs {
        let look = json!({"fill": "#583b01", "clip": true});
        let mut nodes = vec![node(
            "card",
            None,
            "frame",
            [20.0, 20.0, 200.0, 120.0],
            look,
        )];
        nodes.extend(parts);
        let bar = json!({"fill": "#2456d6"});
        nodes.push(child("bar", [180.0, 120.0, 80.0, 10.0], bar));
        let pair = pair(nodes, Affine::IDENTITY, &mut resources);
        assert!(most(&pair) <= 8, "{name}: {}", most(&pair));
    }
}

/// Radii that are the same but for a rounding error, until the spread makes more of it.
#[test]
fn a_shadow_that_is_computed_stays_so_whatever_its_spread() {
    for radius in [8.0, 8.0005, 8.0009, 8.01] {
        for (scale, spread) in [(0.7, 40), (1.0, 12), (1.0, 40), (1.4, 40)] {
            let shadow = json!({"x": 0, "y": 30, "blur": 24, "spread": spread,
                "color": "#00000022"});
            let look = json!({"fill": "#ffffff", "radius": [8, radius, 8, 8],
                "shadow": [shadow]});
            let bounds = [80.0, 60.0, 80.0, 60.0];
            let nodes = vec![card(0.0), child("s", bounds, look)];
            let camera = Affine::translate((0.3, 0.3)) * Affine::scale(scale);
            let pair = pair(nodes, camera, &mut Resources::new());
            assert!(
                most(&pair) <= 8,
                "{radius}, {scale}, {spread}: {}",
                most(&pair)
            );
        }
    }
}

/// How far a computed shadow is off counts where it is, in whatever order they are listed.
#[test]
fn the_order_of_shadows_does_not_change_what_needs_a_layer() {
    let small = json!({"x": 0, "y": 0, "blur": 2, "spread": 0, "color": "#0000001a"});
    let mut kept = 0;
    for (blur, alpha) in [(24, "33"), (24, "66"), (40, "80"), (60, "4d")] {
        for gap in [2.0, 6.0, 12.0, 20.0] {
            let large = json!({"x": 0, "y": 8, "blur": blur, "spread": 0,
                "color": format!("#000000{alpha}")});
            let layers = [[&small, &large], [&large, &small]].map(|shadows| {
                let look = json!({"fill": "#ffffff", "shadow": shadows});
                let over = json!({"fill": "#00000080"});
                let nodes = vec![
                    card(0.0),
                    child("s", [60.0, 60.0, 80.0, 80.0 - gap], look),
                    child("o", [40.0, 120.0, 120.0, 60.0], over),
                ];
                let pair = pair(nodes, Affine::IDENTITY, &mut Resources::new());
                assert!(most(&pair) <= 8, "{}", most(&pair));
                pair.direct.layers
            });
            assert_eq!(layers[0], layers[1], "{blur}, {alpha}, {gap}");
            kept += layers[0];
        }
    }
    println!("layers for two shadows: {kept}");
}

/// The label of a missing image is wider than the image, and reaches into the next part of a view.
#[test]
fn labels_of_what_is_missing_are_whole_in_every_part() {
    let look = json!({"assetId": "gone", "fit": "cover"});
    let mut nodes = vec![node(
        "a",
        None,
        "image",
        [84.0, 30.0, 16.0, 40.0],
        look.clone(),
    )];
    // One of so many that they are culled in groups.
    let row = json!({"fill": "transparent"});
    nodes.push(node("row", None, "frame", [84.0, 80.0, 16.0, 40.0], row));
    nodes.extend((0..200).map(|i| {
        let y = 80.0 + 0.2 * i as f32;
        node(
            &format!("r{i}"),
            Some("row"),
            "image",
            [84.0, y, 16.0, 0.2],
            look.clone(),
        )
    }));
    let scene = grounded(nodes);
    let prepared = Prepared::new(&scene);
    let draw = |x: u16, width: u16, whole_labels: bool| {
        let options = EncodeOptions {
            viewport: Some(Rect::new(0.0, 0.0, width.into(), 160.0)),
            whole_labels,
            ..EncodeOptions::default()
        };
        let mut context = RenderContext::new(width, 160);
        let camera = Affine::translate((-f64::from(x), 0.0));
        let mut resources = Resources::new();
        encode_prepared(
            &mut context,
            &scene,
            &prepared,
            &mut resources,
            camera,
            options,
        );
        context.flush();
        let mut pixmap = Pixmap::new(width, 160);
        context.render(&mut pixmap, &mut vello_cpu::Resources::new());
        pixmap.take_rgba8(ImageAlphaType::Alpha)
    };
    let whole = draw(0, 240, true);
    assert_eq!(whole, draw(0, 240, false), "in view nothing changes");
    let right = |pixels: &[u8]| -> Vec<u8> {
        let rows = pixels.chunks(240 * 4);
        rows.flat_map(|row| row[120 * 4..].to_vec()).collect()
    };
    assert_eq!(draw(120, 120, true), right(&whole), "the right half");
    assert_ne!(
        draw(120, 120, false),
        right(&whole),
        "the option is what does it"
    );
}

/// A board keeps its `Prepared`, its plans and whatever is made for them until something arrives.
#[test]
fn the_image_of_a_fill_that_arrives_late_is_seen() {
    let paint = json!({"type": "image", "assetId": "late", "fit": "tile"});
    let look = json!({"fill": "transparent", "extraFills": [paint], "radius": 9});
    let s = grounded(vec![node(
        "a",
        None,
        "frame",
        [20.0, 20.0, 100.0, 80.0],
        look,
    )]);
    let prepared = Prepared::new(&s);
    let mut resources = Resources::new();
    let draw = |resources: &mut Resources| {
        let options = EncodeOptions {
            direct: true,
            whole_labels: true,
            ..EncodeOptions::default()
        };
        let mut context = RenderContext::new(160, 120);
        let camera = Affine::IDENTITY;
        let stats = encode_prepared(&mut context, &s, &prepared, resources, camera, options);
        context.flush();
        let mut pixmap = Pixmap::new(160, 120);
        context.render(&mut pixmap, &mut vello_cpu::Resources::new());
        let at = pixmap.sample(60, 60);
        (stats.placeholders, [at.r, at.g, at.b, at.a])
    };
    let missing = prepared.missing.key(&s.nodes, &resources);
    assert_ne!(missing, 0);
    assert_eq!(draw(&mut resources), (1, [0xff, 0xe4, 0xe6, 0xff]));
    let blue = pixmap_source([0, 0, 255, 255].repeat(16), 4, 4).unwrap();
    resources.add_image("late", blue);
    assert_eq!(prepared.missing.key(&s.nodes, &resources), 0);
    assert_eq!(draw(&mut resources), (0, [0, 0, 255, 255]));
}
