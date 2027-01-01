//! Direct drawing against the layers it stands in for, on `vello_cpu`.
use crate::lod_tests::{random_nodes, Rng};
use crate::tests::{node, scene};
use crate::{encode_prepared, pixmap_source, EncodeOptions, EncodeStats, Prepared, Resources};
use serde_json::{json, Value};
use vello_common::kurbo::{Affine, Rect};
use vello_common::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext};

const SIZE: (u16, u16) = (400, 300);

/// A scene drawn over white, with its layers and without.
pub(crate) struct Pair {
    pub layered: EncodeStats,
    pub direct: EncodeStats,
    /// By how much a pixel's furthest channel differs, and how many pixels do.
    pub apart: [usize; 256],
}

impl Pair {
    pub fn over(&self, limit: usize) -> usize {
        self.apart[limit + 1..].iter().sum()
    }
}

/// `nodes` over a white ground, which no camera of these tests looks past.
pub(crate) fn grounded(nodes: Vec<Value>) -> crate::PaintScene {
    let ground = [-4000.0, -4000.0, 9000.0, 9000.0];
    let mut all = vec![node(
        "ground",
        None,
        "rectangle",
        ground,
        json!({"fill": "#ffffff"}),
    )];
    all.extend(nodes);
    scene(all, 400.0, 300.0)
}

pub(crate) fn pair(nodes: Vec<Value>, camera: Affine, resources: &mut Resources) -> Pair {
    let s = grounded(nodes);
    let p = Prepared::new(&s);
    let mut draw = |direct| {
        let options = EncodeOptions {
            viewport: Some(Rect::new(0.0, 0.0, SIZE.0.into(), SIZE.1.into())),
            greek_below_px: 4.0,
            direct,
            ..EncodeOptions::default()
        };
        let mut context = RenderContext::new(SIZE.0, SIZE.1);
        let stats = encode_prepared(&mut context, &s, &p, resources, camera, options);
        context.flush();
        let mut pixmap = Pixmap::new(SIZE.0, SIZE.1);
        context.render(&mut pixmap, &mut vello_cpu::Resources::new());
        (stats, pixmap.take_rgba8(ImageAlphaType::Alpha))
    };
    let ((layered, a), (direct, b)) = (draw(false), draw(true));
    let mut apart = [0; 256];
    for (a, b) in a.chunks(4).zip(b.chunks(4)) {
        let channels = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b));
        apart[usize::from(channels.max().unwrap())] += 1;
    }
    Pair {
        layered,
        direct,
        apart,
    }
}

/// `nodes` at a scale and place where nothing falls on whole pixels.
fn look(nodes: Vec<Value>) -> Pair {
    let camera = Affine::translate((7.3, 5.6)) * Affine::scale(1.37);
    pair(nodes, camera, &mut Resources::new())
}

pub(crate) fn card(radius: f32) -> Value {
    let look = json!({"fill": "#ffffff", "radius": radius, "clip": true});
    node("card", None, "frame", [20.0, 20.0, 200.0, 120.0], look)
}

pub(crate) fn child(id: &str, bounds: [f32; 4], look: Value) -> Value {
    node(id, Some("card"), "rectangle", bounds, look)
}

#[test]
fn random_scenes_look_the_same_with_fewer_layers() {
    let (mut layers, mut far) = ((0, 0), 0);
    let scenes = 300;
    for seed in 0..scenes {
        let mut rng = Rng::new(9000 + seed);
        let mut nodes = random_nodes(&mut rng, 40, false);
        for n in &mut nodes {
            if n["shadow"].is_array() && seed % 2 == 0 {
                n["shadow"] = json!([
                    {"x": 2, "y": 2, "blur": 9, "spread": 1, "color": "#0004"},
                    {"x": 1, "y": 0, "blur": 6, "spread": 0, "inset": true, "color": "#0004"}]);
            }
            if n["stroke"].is_object() && seed % 3 > 0 {
                n["stroke"]["color"] = json!(["#456", "#456", "#456", "#456"]);
            }
        }
        let scale = rng.range(0.3, 2.0);
        let at = (rng.range(-40.0, 10.0), rng.range(-40.0, 10.0));
        let camera = Affine::translate(at) * Affine::scale(scale);
        let pair = pair(nodes, camera, &mut Resources::new());
        assert!(
            pair.over(8) < 120_000 / 200,
            "seed {seed}: {}",
            pair.over(8)
        );
        far += pair.over(8);
        layers.0 += pair.layered.layers;
        layers.1 += pair.direct.layers;
    }
    println!("layers {layers:?}, {far} pixels further than 8/255");
    // These boxes overlap at every edge, so most layers have to stay.
    assert!(layers.1 * 10 < layers.0 * 9, "{layers:?}");
    assert_eq!(far, 0, "{far} pixels of {scenes} scenes");
}

#[test]
fn a_computed_shadow_looks_like_the_filter() {
    let (mut most, mut computed, mut all) = (0, 0, 0);
    for (w, h) in [(200.0, 150.0), (110.0, 34.0), (24.0, 24.0), (180.0, 12.0)] {
        for radius in [0.0, 8.0, 200.0] {
            for blur in [0.5, 1.0, 2.0, 4.0, 12.0, 30.0, 60.0] {
                for (alpha, inset) in [("22", false), ("4d", false), ("99", false), ("4d", true)] {
                    let look = json!({"fill": "#ffffff", "radius": radius, "shadow": [{"x": 3,
                        "y": 6, "blur": blur, "spread": 1, "inset": inset,
                        "color": format!("#000000{alpha}")}]});
                    let bounds = [100.0, 75.0, w, h];
                    let nodes = vec![node("a", None, "rectangle", bounds, look)];
                    let pair = pair(nodes, Affine::IDENTITY, &mut Resources::new());
                    let name = format!("{w} x {h}, {radius}, blur {blur}, {alpha}, {inset}");
                    let far = (0..256).rev().find(|&i| pair.apart[i] > 0).unwrap();
                    // One that is as thin as a line is another line, by a part of a pixel.
                    let strength = f64::from(u8::from_str_radix(alpha, 16).unwrap()) / 255.0;
                    let line = (strength * 50.0 / blur) as usize;
                    let allowed = if blur < 6.0 { 40.min(line) } else { 0 };
                    assert!(far <= 5 + allowed, "{name}: {far}");
                    most = most.max(far);
                    computed += usize::from(pair.direct.layers == 0);
                    all += 1;
                }
            }
        }
    }
    println!("{computed} of {all} computed, {most}/255 at most");
    assert!(computed > all * 9 / 10, "{computed} of {all}");
}

/// They are computed for round corners where that does not show, and left to the filter elsewhere.
#[test]
fn a_computed_shadow_of_smoothed_corners_looks_like_the_filter() {
    let (mut computed, mut all) = (0, 0);
    for (radius, smoothing) in [(12.0, 0.6), (12.0, 1.0), (60.0, 0.6), (60.0, 1.0)] {
        for blur in [6.0, 12.0, 20.0, 40.0, 80.0] {
            for (alpha, inset) in [("22", false), ("4d", false), ("4d", true)] {
                let look = json!({"fill": "#ffffff", "radius": radius, "cornerSmoothing": smoothing,
                    "shadow": [{"x": 0, "y": 4, "blur": blur, "spread": 2, "inset": inset,
                        "color": format!("#000000{alpha}")}]});
                let bounds = [60.0, 30.0, 240.0, 240.0];
                let nodes = vec![node("a", None, "rectangle", bounds, look)];
                let pair = pair(nodes, Affine::IDENTITY, &mut Resources::new());
                let far = (0..256).rev().find(|&i| pair.apart[i] > 0).unwrap();
                let name = format!("{radius}, {smoothing}, blur {blur}, {alpha}, {inset}");
                assert!(far <= 5, "{name}: {far}");
                computed += usize::from(pair.direct.layers == 0);
                all += 1;
            }
        }
    }
    println!("{computed} of {all} computed");
    assert!(computed > all / 2 && computed < all, "{computed} of {all}");
}

/// What lies between a smoothed corner and the round one of the same radius.
#[test]
fn a_clip_with_smoothed_corners_cuts_what_only_a_round_one_holds() {
    let bounds = [20.0, 20.0, 240.0, 240.0];
    let look = json!({"fill": "#ffffff", "radius": 60, "cornerSmoothing": 1, "clip": true});
    let card = node("card", None, "frame", bounds, look);
    let mut cut = 0;
    for step in 1..18 {
        let angle = (f64::from(step) * 5.0).to_radians();
        // From just inside of the circle around (80, 80) to the middle.
        let corner = [angle.cos(), angle.sin()].map(|v| (80.0 - 58.3 * v) as f32);
        let to = [corner[0], corner[1], 140.0 - corner[0], 140.0 - corner[1]];
        let nodes = vec![card.clone(), child("in", to, json!({"fill": "#17324d"}))];
        let pair = pair(nodes, Affine::IDENTITY, &mut Resources::new());
        assert_eq!(pair.over(8), 0, "{step}");
        cut += pair.direct.cuts;
    }
    assert!(cut > 4, "{cut}");
}

/// The filter blurs whole pixels, which makes a strong shadow that is hardly blurred another one.
#[test]
fn a_strong_shadow_with_hardly_a_blur_keeps_its_filter() {
    let look = |blur: f64| {
        let shadow = json!([{"x": 0, "y": 6, "blur": blur, "spread": 0, "color": "#000000cc"}]);
        look_at_one(json!({"fill": "#ffffff", "shadow": shadow}))
    };
    let sharp = look(0.5);
    assert_eq!((sharp.direct.layers, sharp.over(0)), (1, 0));
    let narrow = look(3.0);
    assert_eq!((narrow.direct.layers, narrow.over(10)), (0, 0));
    let wide = look(20.0);
    assert_eq!((wide.direct.layers, wide.over(5)), (0, 0));
}

/// Far zoomed in a filter needs layers far larger than the screen, for any number of shadows.
#[test]
fn wide_shadows_are_computed_whatever_is_around_them() {
    let glow = json!({"blur": 16, "color": "#ffffffff", "inset": true});
    let look = |radius: f64, smoothing: f64| {
        json!({"fill": "#ffffff66", "radius": radius, "cornerSmoothing": smoothing,
            "shadow": [{"y": 4, "blur": 24, "color": "#1d2433ff"}, glow]})
    };
    let nodes = |smoothing: f64| -> Vec<Value> {
        let place = |i: usize| [3.0 * i as f32, 2.0 * i as f32, 30.0, 26.0];
        let one = |i: usize| {
            node(
                &format!("n{i}"),
                None,
                "frame",
                place(i),
                look(12.0, smoothing),
            )
        };
        (0..6).map(one).collect()
    };
    for smoothing in [0.0, 0.6, 1.0] {
        let near = Affine::translate((40.0, 30.0)) * Affine::scale(8.0);
        let pair = pair(nodes(smoothing), near, &mut Resources::new());
        assert!(pair.layered.layers >= 12, "{}", pair.layered.layers);
        assert_eq!(pair.direct.layers, 0, "{smoothing}");
        // Each of the twelve is off by as much as the filter is.
        let far = (0..256).rev().find(|&i| pair.apart[i] > 0).unwrap();
        println!("{smoothing}: {far}");
        assert!(far <= 12, "{smoothing}: {far}");
    }
}

/// A soft shadow as wide as those under glass.
fn wide() -> Value {
    json!({"y": 8, "blur": 40, "color": "#1d243340"})
}

/// The narrow ones of a node that are too strong keep their filter, and the wide one needs none for that.
#[test]
fn a_wide_shadow_needs_no_filter_beside_a_narrow_one() {
    let wide = wide();
    let line = json!({"blur": 0.3, "color": "#ffffff", "inset": true});
    let faint = json!({"y": 1, "blur": 0.3, "color": "#000000cc"});
    let ring = json!({"spread": 1, "color": "#ffffff80"});
    // The clip cuts outer ones in one layer when one of them has a filter. Only the wide one reaches it.
    for (name, narrow, cut, from) in [
        ("inside", vec![line], 0, 4.0),
        ("outside", vec![ring, faint], 1, 2.0),
    ] {
        for scale in [0.75, 1.0, 1.9, 3.0, 5.0, 9.0] {
            let look = |shadows: Vec<Value>| {
                let clip = json!({"fill": "#8fe3e0", "clip": true});
                let look = json!({"fill": "#ffffff66", "radius": 20, "shadow": shadows});
                let nodes = [
                    node("clip", None, "frame", [0.0, 0.0, 80.0, 60.0], clip),
                    node("a", Some("clip"), "frame", [10.0, 6.0, 60.0, 44.0], look),
                ];
                worst(&nodes, scale, &mut Resources::new())
            };
            let alone = look(narrow.clone()).direct.layers;
            let both = look([vec![wide.clone()], narrow.clone()].concat());
            let far = (0..256).rev().find(|&i| both.apart[i] > 0).unwrap();
            println!(
                "{name} at {scale}: {} layers, {far} of 255",
                both.direct.layers
            );
            // Until they are blurred at all: a blur, and the cut under or around the box.
            let filtered = scale < from;
            let layers = if filtered { (2, 2 + cut) } else { (0, 0) };
            assert_eq!((alone, both.direct.layers), layers, "{name} at {scale}");
            assert!(
                far <= if filtered { 5 } else { 40 },
                "{name} at {scale}: {far}"
            );
        }
    }
}

/// The modes that make little more of a difference below them than there is do not keep a filter in every frame.
#[test]
fn a_shadow_below_what_blends_is_computed_unless_the_mode_is_steep() {
    let gentle = [
        "multiply",
        "screen",
        "overlay",
        "darken",
        "lighten",
        "hard-light",
        "luminosity",
    ];
    let steep = [
        "color-dodge",
        "color-burn",
        "soft-light",
        "difference",
        "exclusion",
        "hue",
        "saturation",
        "color",
        "plus-lighter",
    ];
    let ground = json!({"fill": "#6b7fa8", "clip": true, "radius": 20});
    let look = |shadows: Value, effects: Value| {
        json!({"fill": "#ffffff30", "radius": 16, "shadow": shadows, "effects": effects,
            "extraFills": [{"type": "solid", "color": "#ffffff18"}]})
    };
    // The lines are the outline of a pane, or of a box. Of that they have to be nearer to what a filter draws.
    let glass = json!([{"type": "glass", "radius": 4}]);
    let shadows = json!([{"y": 1, "blur": 2, "color": "#0b1a2e2e"},
        {"y": 8, "blur": 22, "color": "#0b1a2e29"},
        {"x": 1, "y": 1, "blur": 1, "color": "#ffffffb8", "inset": true},
        {"x": -1, "y": -1, "blur": 1, "color": "#ffffff70", "inset": true}]);
    let modes = gentle.into_iter().chain(steep);
    let modes = modes.flat_map(|mode| [(mode, &glass), (mode, &Value::Null)]);
    for (mode, effects) in modes {
        let is_glass = !effects.is_null();
        let effects = if is_glass { effects.clone() } else { json!([]) };
        for scale in [0.5, 0.75, 1.0, 2.0] {
            let over = json!({"fill": "#ffffff00", "extraFills":
                [{"type": "solid", "color": "#e8a15ec0", "blendMode": mode}]});
            let nodes = [
                node(
                    "root",
                    None,
                    "frame",
                    [0.0, 0.0, 170.0, 120.0],
                    ground.clone(),
                ),
                node(
                    "a",
                    Some("root"),
                    "frame",
                    [20.0, 20.0, 90.0, 60.0],
                    look(shadows.clone(), effects.clone()),
                ),
                node("b", Some("root"), "frame", [70.0, 40.0, 80.0, 60.0], over),
            ];
            let pair = worst(&nodes, scale, &mut Resources::new());
            let far = (0..256).rev().find(|&i| pair.apart[i] > 0).unwrap();
            let (before, after) = (pair.layered.layers, pair.direct.layers);
            println!(
                "{mode} at {scale}, glass {is_glass}: {far} of 255, layers {before} -> {after}"
            );
            if steep.contains(&mode) || !is_glass && scale < 1.0 {
                assert_eq!((far, after), (0, before), "{mode} at {scale}");
                continue;
            }
            // Each shadow had two: its blur, and the cut around or inside of the box.
            assert_eq!(after, before - 8, "{mode} at {scale}");
            assert!(far <= 20, "{mode} at {scale}: {far}");
        }
    }
}

/// Nor does it need one where the narrow ones of its node are too much only together with those of
/// another.
#[test]
fn a_wide_shadow_needs_no_filter_beside_those_of_neighbors() {
    let wide = wide();
    let faint = json!({"y": 1, "blur": 1, "color": "#000000e0"});
    let row = |count: usize| {
        let look = json!({"fill": "#ffffff66", "radius": 8, "shadow": [wide, faint]});
        let place = |i: usize| [30.0 + 41.0 * i as f32, 30.0, 40.0, 40.0];
        let one = |i: usize| node(&format!("n{i}"), None, "frame", place(i), look.clone());
        let nodes: Vec<Value> = (0..count).map(one).collect();
        worst(&nodes, 1.0, &mut Resources::new())
    };
    assert_eq!(row(1).direct.layers, 0);
    let two = row(2);
    // The narrow one of each: its blur, and the cut under its box.
    assert_eq!((two.layered.layers, two.direct.layers), (8, 4));
    assert_alike("neighbors", &two);
}

fn look_at_one(look: Value) -> Pair {
    let bounds = [40.0, 40.0, 100.0, 60.0];
    self::look(vec![node("a", None, "rectangle", bounds, look)])
}

#[test]
fn a_clip_cuts_single_parts_without_a_layer() {
    // A picture at the top of a round card, over its corners, and text-like bars inside.
    let head = child(
        "head",
        [20.0, 20.0, 200.0, 60.0],
        json!({"fill": "#2456d6"}),
    );
    let bar = child("bar", [36.0, 90.0, 120.0, 10.0], json!({"fill": "#17324d"}));
    let pair = look(vec![card(16.0), head.clone(), bar]);
    assert_eq!((pair.layered.layers, pair.layered.cuts), (1, 0));
    assert_eq!((pair.direct.layers, pair.direct.cuts), (0, 1), "the head");
    // A layer rounds to 8 bits once more.
    assert_eq!(pair.over(2), 0);

    // Two over the same corner: only a layer blends them before the cut.
    let badge = child(
        "badge",
        [20.0, 20.0, 40.0, 30.0],
        json!({"fill": "#d62456"}),
    );
    let pair = look(vec![card(16.0), head, badge]);
    assert_eq!((pair.direct.layers, pair.direct.cuts), (1, 0));
    assert_eq!(pair.over(0), 0);
}

#[test]
fn what_sticks_out_is_cut_with_its_children_shadows_and_strokes() {
    let stroke = json!({"color": ["#123", "#123", "#123", "#123"], "width": [2, 2, 2, 2],
        "align": "outside"});
    for (radius, cuts) in [(0.0, 2), (30.0, 3)] {
        let nodes = vec![
            card(radius),
            child(
                "a",
                [180.0, 40.0, 90.0, 40.0],
                json!({"fill": "transparent", "kind": "frame"}),
            ),
            node(
                "a1",
                Some("a"),
                "rectangle",
                [185.0, 45.0, 80.0, 10.0],
                json!({"fill": "#2456d6"}),
            ),
            // A shadow and an outline that stick out, of boxes that do not.
            child(
                "b",
                [40.0, 100.0, 60.0, 34.0],
                json!({"fill": "#ffeecc", "shadow":
                    [{"x": 0, "y": 6, "blur": 12, "spread": 0, "color": "#1d243326"}]}),
            ),
            child(
                "c",
                [21.0, 40.0, 40.0, 30.0],
                json!({"fill": "transparent", "stroke": stroke}),
            ),
        ];
        let pair = look(nodes);
        assert_eq!(pair.direct.layers, 0, "radius {radius}");
        assert_eq!(pair.direct.cuts, cuts, "radius {radius}");
        assert_eq!(pair.layered.layers, 2);
        assert_eq!(pair.over(5), 0, "radius {radius}");
    }
}

/// A row as high as its cards cuts their shadows, which meet in the gaps between them.
#[test]
fn cards_that_fill_a_row_need_no_layer_for_soft_shadows() {
    for (color, layers) in [("#1d243322", 0), ("#1d2433", 1)] {
        let shadow = json!([{"x": 0, "y": 4, "blur": 12, "spread": 0, "color": color}]);
        let row = json!({"fill": "transparent", "clip": true});
        let mut nodes = vec![node("row", None, "frame", [20.0, 20.0, 288.0, 100.0], row)];
        nodes.extend((0..3).map(|i| {
            let look = json!({"fill": "#ffffff", "radius": 12, "shadow": shadow});
            let bounds = [20.0 + 104.0 * i as f32, 20.0, 80.0, 100.0];
            node(&format!("card{i}"), Some("row"), "frame", bounds, look)
        }));
        let pair = look(nodes);
        // Strong ones would show at the edge of the row, under the cards that end there.
        assert_eq!((pair.layered.layers, pair.direct.layers), (4, layers));
        assert_eq!(pair.over(8), 0, "{color}");
    }
}

#[test]
fn text_is_cut_only_where_its_glyphs_reach_the_edge() {
    let font = json!({"id": "noto", "family": "FAgent Noto Sans", "weight": 400,
        "style": "normal", "url": "/resources/noto.ttf",
        "hash": "bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d"});
    let bytes = include_bytes!("../../../renderer/fonts/NotoSans.ttf");
    let mut resources = Resources::new();
    let font = serde_json::from_value(font).unwrap();
    resources.add_font(&font, bytes).unwrap();
    // The first line is close to the edge, the second one over it.
    for (x, cuts) in [(24.0, 0), (12.0, 1)] {
        let text = json!({"fontId": "noto", "fill": "#17324d", "fontSize": 30, "lineHeight": 40,
            "lines": [{"text": "Boards", "x": 0, "y": 30, "width": 100}]});
        let bounds = [x, 40.0, 100.0, 40.0];
        let nodes = vec![card(0.0), node("t", Some("card"), "text", bounds, text)];
        let camera = Affine::translate((7.3, 5.6)) * Affine::scale(1.37);
        let pair = pair(nodes, camera, &mut resources);
        assert_eq!((pair.layered.layers, pair.layered.glyphs), (1, 6));
        assert_eq!((pair.direct.layers, pair.direct.cuts), (0, cuts), "{x}");
        assert_eq!(pair.over(2), 0, "{x}");
    }
}

#[test]
fn a_clip_that_is_out_of_view_is_no_work() {
    let head = child(
        "head",
        [20.0, 20.0, 200.0, 60.0],
        json!({"fill": "#2456d6"}),
    );
    let nodes = vec![card(16.0), head];
    // Only the middle of the card is on screen.
    let camera = Affine::translate((-900.0, -500.0)) * Affine::scale(12.0);
    let pair = pair(nodes, camera, &mut Resources::new());
    assert_eq!((pair.layered.layers, pair.over(0)), (1, 0));
    assert_eq!((pair.direct.layers, pair.direct.cuts), (0, 0));
}

#[test]
fn an_image_is_cut_by_its_own_box() {
    let mut resources = Resources::new();
    let rgba = (0..64 * 48)
        .flat_map(|i| [(i % 64 * 4) as u8, (i / 64 * 5) as u8, 120, 255])
        .collect();
    resources.add_image("photo", pixmap_source(rgba, 64, 48).unwrap());
    for fit in ["cover", "contain", "fill"] {
        for opacity in [1.0, 0.5] {
            let look = json!({"assetId": "photo", "fit": fit, "radius": 14, "opacity": opacity});
            let nodes = vec![node("a", None, "image", [30.0, 20.0, 150.0, 90.0], look)];
            let camera = Affine::translate((7.3, 5.6)) * Affine::scale(1.37);
            let pair = pair(nodes, camera, &mut resources);
            assert_eq!((pair.layered.layers, pair.direct.layers), (1, 0), "{fit}");
            assert!(pair.over(2) == 0, "{fit} {opacity}: {}", pair.over(2));
        }
    }
}

/// `nodes` at `scale`, at several places between two pixels: the worst of them.
pub(crate) fn worst(nodes: &[Value], scale: f64, resources: &mut Resources) -> Pair {
    let places = (0..5).map(|step| 40.0 + 0.2 * f64::from(step));
    let pairs = places.map(|at| {
        let camera = Affine::translate((at, at)) * Affine::scale(scale);
        pair(nodes.to_vec(), camera, resources)
    });
    let most = |pair: &Pair| (0..256).rev().find(|&i| pair.apart[i] > 0).unwrap();
    pairs.max_by_key(most).unwrap()
}

pub(crate) fn assert_alike(name: &str, pair: &Pair) {
    let most = (0..256).rev().find(|&i| pair.apart[i] > 0).unwrap();
    println!(
        "{name}: {most} of 255 at most, {} pixels over 8; layers {} -> {}",
        pair.over(8),
        pair.layered.layers,
        pair.direct.layers
    );
    assert!(most <= 8, "{name}: {most}");
}

#[test]
fn an_image_over_its_own_fill_is_two_parts() {
    let mut resources = Resources::new();
    let white = pixmap_source(vec![255; 16 * 16 * 4], 16, 16).unwrap();
    resources.add_image("white", white);
    let look = json!({"assetId": "white", "fit": "fill", "fill": "#000000"});
    let bounds = [150.0, 40.0, 120.0, 60.0];
    let nodes = [card(0.0), node("i", Some("card"), "image", bounds, look)];
    assert_alike("image", &worst(&nodes, 1.0, &mut resources));
}

#[test]
fn many_faint_shadows_add_up() {
    let shadow =
        json!({"x": 0, "y": 0, "blur": 0, "spread": 400, "inset": true, "color": "#0000004d"});
    let look = json!({"fill": "transparent", "shadow": vec![shadow; 8]});
    let nodes = [card(0.0), child("s", [150.0, 40.0, 120.0, 60.0], look)];
    assert_alike("inset", &worst(&nodes, 1.0, &mut Resources::new()));
    // Blurred ones, computed one by one.
    let shadow = json!({"x": 0, "y": 0, "blur": 12, "spread": 2, "color": "#0000004d"});
    let look = json!({"fill": "#ffffff", "radius": 17, "shadow": vec![shadow; 8]});
    let nodes = [node(
        "s",
        None,
        "rectangle",
        [60.0, 60.0, 110.0, 34.0],
        look,
    )];
    assert_alike("outer", &worst(&nodes, 1.0, &mut Resources::new()));
}

#[test]
fn what_is_near_the_edge_depends_on_the_scale() {
    let over = child(
        "over",
        [150.0, 40.0, 120.0, 60.0],
        json!({"fill": "#000000"}),
    );
    let near = child(
        "near",
        [150.0, 40.0, 68.9, 60.0],
        json!({"fill": "#ffffff"}),
    );
    let nodes = [card(0.0), over, near];
    for scale in [0.5, 0.2, 0.05] {
        assert_alike(
            &format!("near at {scale}"),
            &worst(&nodes, scale, &mut Resources::new()),
        );
    }
}

#[test]
fn a_hard_shadow_that_ends_at_the_edge_counts() {
    let shadow = json!([{"x": 20, "y": 0, "blur": 0, "spread": 0, "color": "#000000"}]);
    let nodes = [
        card(0.0),
        child(
            "a",
            [140.0, 40.0, 60.0, 60.0],
            json!({"fill": "#ffffff", "shadow": shadow}),
        ),
        child("b", [205.0, 30.0, 60.0, 80.0], json!({"fill": "#ffffff"})),
    ];
    assert_alike("hard shadow", &worst(&nodes, 1.0, &mut Resources::new()));
}

#[test]
fn a_grid_of_small_controls_with_a_narrow_blur() {
    let shadow = json!([{"x": 0, "y": 1, "blur": 1, "spread": 0, "color": "#0000004d"}]);
    let look = json!({"fill": "#ffffff", "radius": 4, "shadow": shadow});
    let nodes: Vec<Value> = (0..24 * 12)
        .map(|i| {
            let (x, y) = ((i % 24) as f32 * 14.3, (i / 24) as f32 * 20.7);
            node(
                &format!("c{i}"),
                None,
                "rectangle",
                [x, y, 9.0, 14.0],
                look.clone(),
            )
        })
        .collect();
    for (scale, most) in [(0.55, 20), (1.0, 12), (1.3, 10)] {
        let pair = worst(&nodes, scale, &mut Resources::new());
        assert_eq!((pair.direct.layers, pair.over(most)), (0, 0), "at {scale}");
    }
}

/// No pixel may be further from the layers than the project's comparisons count.
pub(crate) fn assert_close(far: usize, worst: u8) {
    assert_eq!(far, 0, "{worst} of 255");
}
