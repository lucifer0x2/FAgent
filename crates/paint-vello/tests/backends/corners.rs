//! `cornerSmoothing`: everything that is drawn along a box's outline follows the one curve.
use crate::support::{both, cpu, gpu, node, Drawn, Pixels, PARITY};
use fagent_paint_vello::vello_common::kurbo::Affine;
use fagent_paint_vello::{encode_nodes, EncodeOptions, PaintScene, Prepared, Resources};
use serde_json::{json, Value};
use std::time::Instant;

/// `photo`: bands of three colors, 32 × 32 px.
fn photo() -> (&'static str, u32, u32, Vec<u8>) {
    let band = |i: usize| [[232, 161, 94, 255], [36, 86, 214, 255], [0, 163, 92, 255]][i % 3];
    let pixels = (0..32 * 32).flat_map(|i| band((i % 32 + i / 32) / 6));
    ("photo", 32, 32, pixels.collect())
}

fn shown(nodes: Vec<Value>, scale: f64) -> Drawn {
    Drawn {
        scale,
        assets: vec![photo()],
        ..Drawn::new(nodes)
    }
}

/// Every use of an outline, one cell of 140 × 110 px each, for one smoothing.
fn cells(nodes: &mut Vec<Value>, smoothing: f64, (x, y): (f64, f64)) {
    let sides = |color: Value, width: Value, align: &str| json!({"color": color, "width": width, "align": align});
    let even = |color: &str, width: f64, align: &str| {
        sides(
            json!([color, color, color, color]),
            json!([width, width, width, width]),
            align,
        )
    };
    let dashed = |color: &str, width: f64, align: &str| {
        let mut stroke = even(color, width, align);
        stroke["dash"] = json!([10, 5]);
        stroke
    };
    let soft =
        json!({"x": 0, "y": 6, "blur": 14, "spread": 3, "color": "#13182a80", "inset": false});
    let hard =
        json!({"x": 5, "y": 5, "blur": 0, "spread": 4, "color": "#d6245680", "inset": false});
    let inner =
        json!({"x": 0, "y": 4, "blur": 10, "spread": 2, "color": "#13182acc", "inset": true});
    let looks: [(&str, [f64; 2], Value); 12] = [
        (
            "rectangle",
            [100.0, 96.0],
            json!({"radius": 24, "fill": "#2456d6"}),
        ),
        (
            "rectangle",
            [104.0, 96.0],
            json!({"radius": [44, 8, 26, 0], "fill": "#2456d6"}),
        ),
        (
            "rectangle",
            [110.0, 40.0],
            json!({"radius": 20, "fill": "transparent", "extraFills": [{"type": "image",
                "assetId": "photo", "fit": "tile", "scale": 0.5}]}),
        ),
        (
            "rectangle",
            [110.0, 60.0],
            json!({"radius": 24, "fill": "transparent", "extraFills": [{"type": "conic", "angle": 0,
                "center": [0.5, 0.5], "stops": [[0, "#2456d6"], [0.5, "#00a35c"], [1, "#2456d6"]]}]}),
        ),
        (
            "rectangle",
            [100.0, 96.0],
            json!({"radius": 24, "fill": "#e8a15e66",
            "stroke": even("#17324d", 6.0, "inside"),
            "extraStrokes": [even("#00a35c", 4.0, "outside")]}),
        ),
        (
            "rectangle",
            [100.0, 96.0],
            json!({"radius": 24, "fill": "#f4f6fa",
            "stroke": dashed("#d62456", 4.0, "center")}),
        ),
        (
            "rectangle",
            [96.0, 80.0],
            json!({"radius": [30, 30, 12, 40], "fill": "#f4f6fa",
            "stroke": sides(json!(["#2456d6", "#00a35c", "#d62456", "#e8a15e"]), json!([4, 8, 12, 2]), "inside")}),
        ),
        (
            "rectangle",
            [96.0, 84.0],
            json!({"radius": 24, "fill": "#ffffff88", "shadow": [soft, hard]}),
        ),
        (
            "rectangle",
            [100.0, 96.0],
            json!({"radius": 24, "fill": "#ffffff", "shadow": [inner],
            "stroke": even("#2456d6", 3.0, "inside")}),
        ),
        (
            "image",
            [100.0, 96.0],
            json!({"radius": 24, "assetId": "photo", "fit": "cover",
            "stroke": even("#17324d55", 3.0, "inside")}),
        ),
        (
            "image",
            [100.0, 96.0],
            json!({"radius": 24, "assetId": "gone"}),
        ),
        (
            "frame",
            [100.0, 96.0],
            json!({"radius": 24, "fill": "#17324d", "clip": true}),
        ),
    ];
    for (i, (kind, [w, h], mut look)) in looks.into_iter().enumerate() {
        let (column, row) = ((i % 6) as f64, (i / 6) as f64);
        let at = [
            x + 140.0 * column + (140.0 - w) / 2.0,
            y + 110.0 * row + (110.0 - h) / 2.0,
        ];
        if smoothing > 0.0 {
            look["cornerSmoothing"] = json!(smoothing);
        }
        let id = format!("{smoothing}-{i}");
        nodes.push(node(&id, None, kind, [at[0], at[1], w, h], look));
        if kind == "frame" {
            let bar = |part: usize, fill: &str, height: f64| {
                let bounds = [at[0] - 5.0, at[1] + h - height, w + 10.0, height];
                node(
                    &format!("{id}-{part}"),
                    Some(&id),
                    "rectangle",
                    bounds,
                    json!({"fill": fill}),
                )
            };
            nodes.extend([bar(0, "#e8a15e", 101.0), bar(1, "#2456d6", 36.0)]);
        }
    }
}

const SHEET: (u16, u16) = (840, 660);

/// Written with `FAGENT_PICTURES`, for the pictures of other painters.
fn sheet() -> Vec<Value> {
    let (width, height) = (f64::from(SHEET.0), f64::from(SHEET.1));
    let ground = json!({"fill": "#ffffff"});
    let mut nodes = vec![node(
        "ground",
        None,
        "rectangle",
        [0.0, 0.0, width, height],
        ground,
    )];
    for (i, smoothing) in [0.0, 0.6, 1.0].into_iter().enumerate() {
        cells(&mut nodes, smoothing, (0.0, 220.0 * i as f64));
    }
    nodes
}

#[test]
fn every_use_of_an_outline_on_both_backends() {
    let nodes = sheet();
    if let Some(directory) = std::env::var_os("FAGENT_PICTURES") {
        let path = std::path::Path::new(&directory).join("corners.json");
        std::fs::write(path, serde_json::to_vec(&nodes).unwrap()).unwrap();
    }
    both("corners", &shown(nodes.clone(), 1.0), SHEET, PARITY);
    both(
        "corners-6x",
        &shown(nodes, 6.0),
        (6 * SHEET.0, 6 * SHEET.1),
        PARITY,
    );
}

const BOX: [f64; 4] = [10.0, 10.0, 100.0, 80.0];
const SIZE: (u16, u16) = (480, 400);
const SCALE: f64 = 4.0;

/// `look` on a box, white on nothing, with the corners of `corners`.
fn on(corners: &Value, kind: &str, look: Value) -> Pixels {
    let mut all = corners.clone();
    all.as_object_mut()
        .unwrap()
        .extend(look.as_object().unwrap().clone());
    cpu(&shown(vec![node("a", None, kind, BOX, all)], SCALE), SIZE)
}

fn alpha(pixels: &Pixels) -> impl Iterator<Item = u8> + '_ {
    pixels.rgba.iter().skip(3).step_by(4).copied()
}

/// How far the alphas are apart at most.
fn alphas_apart(a: &Pixels, b: &Pixels) -> u8 {
    alpha(a)
        .zip(alpha(b))
        .map(|(a, b)| a.abs_diff(b))
        .max()
        .unwrap()
}

fn corner_cases() -> Vec<Value> {
    let radii = [json!(24), json!([40, 10, 24, 0]), json!([60, 60, 20, 20])];
    let cases = radii.iter().flat_map(|radius| {
        [0.0, 0.6, 1.0].map(|s| json!({"radius": radius, "cornerSmoothing": s}))
    });
    cases.collect()
}

#[test]
fn fill_clip_image_and_placeholder_cover_the_same_pixels() {
    for corners in corner_cases() {
        let fill = on(&corners, "rectangle", json!({"fill": "#ffffff"}));
        let mut clip = corners.clone();
        clip["clip"] = json!(true);
        let child = json!({"fill": "#ffffff"});
        let nodes = vec![
            node("a", None, "frame", BOX, clip),
            node("b", Some("a"), "rectangle", [0.0, 0.0, 200.0, 200.0], child),
        ];
        let clipped = cpu(&shown(nodes, SCALE), SIZE);
        assert!(alphas_apart(&fill, &clipped) <= 1, "clip {corners}");
        let stops = json!([[0, "#2456d6"], [1, "#e8a15e"]]);
        for paint in [
            json!({"type": "linear", "angle": 40, "stops": stops}),
            json!({"type": "linear", "from": [0, 0], "to": [1, 0.4], "stops": stops}),
            json!({"type": "radial", "angle": 20, "radius": [80, 40], "stops": stops}),
            json!({"type": "conic", "stops": stops}),
            json!({"type": "diamond", "stops": stops}),
            json!({"type": "image", "assetId": "photo", "fit": "cover"}),
            json!({"type": "image", "assetId": "photo", "fit": "tile", "scale": 0.5}),
        ] {
            let look = json!({"fill": "transparent", "extraFills": [paint]});
            let painted = on(&corners, "rectangle", look);
            assert!(alphas_apart(&fill, &painted) <= 1, "{paint} {corners}");
        }
        let image = on(
            &corners,
            "image",
            json!({"assetId": "photo", "fit": "cover"}),
        );
        assert!(alphas_apart(&fill, &image) <= 1, "image {corners}");
        if corners["cornerSmoothing"] != 0.0 {
            // Below its label, which reaches out of the box.
            let below = fill.rgba.len() / 2;
            let mut missing = on(&corners, "image", json!({"assetId": "gone"}));
            missing.rgba[..below].copy_from_slice(&fill.rgba[..below]);
            let apart = alphas_apart(&fill, &missing);
            assert!(apart <= 1, "placeholder {corners}");
        }
    }
}

/// Pixels that are partly covered in both: there a seam shows.
fn seam(corners: &Value, below: Value, whole: &Pixels) -> u8 {
    let shown = on(corners, "rectangle", below);
    let inside = alpha(whole)
        .zip(alpha(&shown))
        .filter(|(whole, _)| *whole == 255);
    inside.map(|(_, shown)| 255 - shown).max().unwrap()
}

#[test]
fn strokes_and_shadows_leave_no_gap_to_the_box() {
    let stroke = |width: f64, align: &str| json!({"color": ["#ffffff", "#ffffff", "#ffffff", "#ffffff"], "width": [width, width, width, width], "align": align});
    for corners in corner_cases() {
        let fill = on(&corners, "rectangle", json!({"fill": "#ffffff"}));
        // The outer edge of an inside stroke is that of the fill.
        let inside = json!({"fill": "#ffffff", "stroke": stroke(6.0, "inside")});
        let ring = on(
            &corners,
            "rectangle",
            json!({"stroke": stroke(6.0, "inside")}),
        );
        assert!(alpha(&ring)
            .zip(alpha(&fill))
            .all(|(ring, fill)| ring <= fill.saturating_add(1)));
        assert_eq!(seam(&corners, inside, &fill), 0, "{corners}");
        // An outside one starts there, and a shadow under a box that lets it through ends there:
        // where both have half a pixel, a quarter of the ground shows, as with round corners.
        let outside = json!({"fill": "#ffffff", "stroke": stroke(6.0, "outside")});
        let wider = on(
            &corners,
            "rectangle",
            json!({"stroke": stroke(12.0, "center"), "fill": "#ffffff"}),
        );
        assert!(seam(&corners, outside, &wider) <= 66, "{corners}");
        let shadow = json!([{"spread": 6, "color": "#ffffff"}]);
        // Translucent, so that the shadow is cut; what is left of it and the fill meet.
        let cut = json!({"fill": "#fffffffe", "shadow": shadow});
        assert!(seam(&corners, cut, &fill) <= 66, "{corners}");
        // An inset shadow without blur starts at the inner edge of the stroke.
        let inset = json!([{"spread": 5, "color": "#ffffff", "inset": true}]);
        let both = json!({"stroke": stroke(6.0, "inside"), "shadow": inset});
        let eleven = on(
            &corners,
            "rectangle",
            json!({"stroke": stroke(11.0, "inside")}),
        );
        assert!(seam(&corners, both, &eleven) <= 66, "{corners}");
        // Dashes stay in the ring of a stroke without them, and cover all of it with their gaps.
        let dashed = |on: f64, off: f64| {
            let mut stroke = stroke(6.0, "inside");
            stroke["dash"] = json!([on, off]);
            json!({ "stroke": stroke })
        };
        let part = self::on(&corners, "rectangle", dashed(9.0, 4.0));
        assert!(alpha(&part)
            .zip(alpha(&ring))
            .all(|(part, ring)| part <= ring.saturating_add(1)));
        let covered = |pixels: &Pixels| alpha(pixels).map(f64::from).sum::<f64>();
        let share = covered(&part) / covered(&ring);
        assert!((share - 9.0 / 13.0).abs() < 0.03, "{corners}: {share}");
    }
}

/// Dashes that lie over the gaps of others leave nothing of the ring out, also where its inner edge bends
/// tighter than an arc.
#[test]
fn dashes_and_their_gaps_are_all_of_the_ring() {
    let c = "#ffffff";
    let drawn = |radius: f64, smoothing: f64, more: Value| {
        let mut stroke =
            json!({"color": [c, c, c, c], "width": [16, 16, 16, 16], "align": "inside"});
        let more = more.as_object().unwrap().clone();
        stroke.as_object_mut().unwrap().extend(more);
        let look = json!({"radius": radius, "cornerSmoothing": smoothing, "stroke": stroke});
        let bounds = [0.0, 0.0, 200.0, 160.0];
        let nodes = vec![node("a", None, "rectangle", bounds, look)];
        cpu(&shown(nodes, SCALE), (800, 640))
    };
    for radius in [12.0, 16.0, 17.0, 20.0, 24.0, 30.0] {
        for smoothing in [0.0, 0.6, 1.0] {
            let ring = drawn(radius, smoothing, json!({}));
            let dash = |offset: f64| json!({"dash": [26, 14], "dashOffset": offset});
            let parts = [3.7, 23.7].map(|offset| drawn(radius, smoothing, dash(offset)));
            let [one, two] = [&parts[0], &parts[1]].map(alpha);
            let both = one.zip(two).map(|(one, two)| one.max(two));
            let left_out = alpha(&ring)
                .zip(both)
                .filter(|(ring, both)| *ring == 255 && *both < 250);
            assert_eq!(left_out.count(), 0, "{radius} {smoothing}");
        }
    }
}

#[test]
fn a_smoothed_corner_is_the_one_of_figma_and_not_the_circle() {
    // Where the outline is on rows below the top edge, for a radius of 24 at 60 % and at 100 %: from
    // the cubic of Figma's export and by hand.
    const FINE: f64 = 16.0;
    let width = |smoothing: f64, row: u32| {
        let corners = json!({"radius": 24, "cornerSmoothing": smoothing});
        let look =
            json!({"radius": corners["radius"], "cornerSmoothing": smoothing, "fill": "#ffffff"});
        let bounds = [0.0, 0.0, 110.0, 100.0];
        let drawn = Drawn {
            scale: FINE,
            ..Drawn::new(vec![node("a", None, "rectangle", bounds, look)])
        };
        let pixels = cpu(&drawn, (1760, 1600));
        let covered: f64 = (0..880)
            .map(|x| f64::from(pixels.at(x, row)[3]) / 255.0)
            .sum();
        (880.0 - covered) / FINE
    };
    let expected = |smoothing: f64, row: u32| {
        let y = (f64::from(row) + 0.5) / FINE;
        if smoothing == 0.0 {
            return 24.0 - (y * (48.0 - y)).sqrt();
        }
        // The curve from the edge at (1 + s) r, solved for the row.
        let angle = std::f64::consts::FRAC_PI_4 * smoothing;
        let end = (24.0 * (1.0 - angle.sin()), 24.0 * (1.0 - angle.cos()));
        let t = (y / end.1).cbrt();
        let (from, last) = (24.0 * (1.0 + smoothing), 24.0 * (1.0 - (angle / 2.0).tan()));
        let middle = from - (from - last) * 2.0 / 3.0;
        let u = 1.0 - t;
        u * u * u * from + 3.0 * u * u * t * middle + 3.0 * u * t * t * last + t * t * t * end.0
    };
    for smoothing in [0.0, 0.6, 1.0] {
        for row in [4, 12, 24, 50] {
            let (drawn, expected) = (width(smoothing, row), expected(smoothing, row));
            assert!(
                (drawn - expected).abs() < 0.2,
                "{smoothing} {row}: {drawn} {expected}"
            );
        }
    }
}

#[test]
fn what_leaves_no_room_for_smoothing_is_drawn_as_before() {
    let looks = [
        json!({"radius": 0, "fill": "#2456d6"}),
        json!({"radius": 40, "fill": "#2456d6", "shadow": [{"y": 4, "blur": 12, "color": "#13182a80"}]}),
        json!({"radius": 500, "fill": "#2456d6"}),
    ];
    for look in looks {
        let draw = |more: Value| {
            let mut look = look.clone();
            look.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            cpu(
                &Drawn::new(vec![node(
                    "a",
                    None,
                    "rectangle",
                    [10.0, 10.0, 100.0, 80.0],
                    look,
                )]),
                (120, 100),
            )
        };
        let plain = draw(json!({}));
        assert_eq!(draw(json!({"cornerSmoothing": 0})).rgba, plain.rgba);
        assert_eq!(
            draw(json!({"cornerSmoothing": 1})).rgba,
            plain.rgba,
            "{look}"
        );
    }
}

/// What a frame of 1,000 boxes costs on this machine, round and smoothed:
/// `cargo test --release -p fagent-paint-vello --features "export gpu" --test backends -- --ignored --nocapture thousand`
#[test]
#[ignore = "a measurement"]
fn a_thousand_boxes() {
    let soft =
        json!([{"x": 0, "y": 2, "blur": 8, "spread": 0, "color": "#13182a26", "inset": false}]);
    let color = "#17324d";
    let line =
        json!({"color": [color, color, color, color], "width": [1, 1, 1, 1], "align": "inside"});
    let looks = [
        ("fill", json!({"fill": "#ffffff"})),
        ("fill, stroke", json!({"fill": "#ffffff", "stroke": line})),
        ("fill, shadow", json!({"fill": "#ffffff", "shadow": soft})),
    ];
    for (name, look) in looks {
        for smoothing in [0.0, 0.6] {
            let boxes = (0..1000).map(|i| {
                let at = [
                    f64::from(i % 40) * 48.0 + 8.0,
                    f64::from(i / 40) * 40.0 + 8.0,
                ];
                let mut look = look.clone();
                look["radius"] = json!(8);
                if smoothing > 0.0 {
                    look["cornerSmoothing"] = json!(smoothing);
                }
                node(
                    &i.to_string(),
                    None,
                    "rectangle",
                    [at[0], at[1], 32.0, 24.0],
                    look,
                )
            });
            let nodes: Vec<Value> = boxes.collect();
            let scene: PaintScene = serde_json::from_value(json!({ "nodes": nodes })).unwrap();
            let prepared = Prepared::new(&scene);
            let mut resources = Resources::new();
            for direct in [false, true] {
                let options = EncodeOptions {
                    direct,
                    ..EncodeOptions::default()
                };
                let camera = Affine::scale(2.0);
                let mut board = vello_gpu::Scene::new(3840, 2160);
                let mut layers = 0;
                let median = |run: &mut dyn FnMut()| {
                    let mut times: Vec<f64> = (0..40)
                        .map(|_| {
                            let start = Instant::now();
                            run();
                            start.elapsed().as_secs_f64() * 1e3
                        })
                        .collect();
                    times.sort_by(f64::total_cmp);
                    times[times.len() / 2]
                };
                let record = median(&mut || {
                    board.reset();
                    let (nodes, resources) = (&scene.nodes, &mut resources);
                    layers = encode_nodes(&mut board, nodes, &prepared, resources, camera, options)
                        .layers;
                });
                let picture = Drawn {
                    scene: serde_json::from_value(json!({ "nodes": nodes })).unwrap(),
                    options,
                    scale: 2.0,
                    assets: Vec::new(),
                };
                let whole = median(&mut || drop(gpu(&picture, (3840, 2160))));
                println!(
                    "{name}, {smoothing}, direct {direct}: {record:.2} ms to record, {layers} layers, \
                     {whole:.1} ms with the GPU, a new renderer and reading it back"
                );
            }
        }
    }
}
