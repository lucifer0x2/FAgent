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
struct Pair {
    layered: EncodeStats,
    direct: EncodeStats,
    /// By how much a pixel's furthest channel differs, and how many pixels do.
    apart: [usize; 256],
}

impl Pair {
    fn over(&self, limit: usize) -> usize {
        self.apart[limit + 1..].iter().sum()
    }
}

/// `nodes` over a white ground, which no camera of these tests looks past.
fn grounded(nodes: Vec<Value>) -> crate::PaintScene {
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

fn pair(nodes: Vec<Value>, camera: Affine, resources: &mut Resources) -> Pair {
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

fn card(radius: f32) -> Value {
    let look = json!({"fill": "#ffffff", "radius": radius, "clip": true});
    node("card", None, "frame", [20.0, 20.0, 200.0, 120.0], look)
}

fn child(id: &str, bounds: [f32; 4], look: Value) -> Value {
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
    assert!(layers.1 * 10 < layers.0 * 8, "{layers:?}");
    // What lies inside a clip but in the pixels of its edge is not cut again.
    assert!(far < scenes as usize * 120_000 / 10_000, "{far}");
}

#[test]
fn a_computed_shadow_looks_like_the_filter() {
    let mut most = 0;
    for (w, h) in [(200.0, 150.0), (110.0, 34.0), (24.0, 24.0), (180.0, 12.0)] {
        for (radius, blur) in [0.0, 8.0, 200.0]
            .into_iter()
            .flat_map(|r| [2.0, 4.0, 12.0, 30.0, 60.0].map(|b| (r, b)))
        {
            for inset in [false, true] {
                let look = json!({"fill": "#ffffff", "radius": radius, "shadow": [{"x": 3, "y": 6,
                    "blur": blur, "spread": 1, "inset": inset, "color": "#0000004d"}]});
                let bounds = [100.0, 75.0, w, h];
                let nodes = vec![node("a", None, "rectangle", bounds, look)];
                let pair = pair(nodes, Affine::IDENTITY, &mut Resources::new());
                let name = format!("{w} x {h}, radius {radius}, blur {blur}, inset {inset}");
                assert!(pair.layered.layers > 0 && pair.direct.layers == 0, "{name}");
                assert!(pair.over(8) < 60, "{name}: {}", pair.over(8));
                most = most.max((0..256).rev().find(|&i| pair.apart[i] > 0).unwrap());
            }
        }
    }
    println!("{most}/255 at most");
    assert!(most <= 11, "{most}");
}

#[test]
fn a_strong_shadow_keeps_its_filter() {
    let shadow = json!([{"x": 0, "y": 6, "blur": 20, "spread": 0, "color": "#000000cc"}]);
    let look = json!({"fill": "#ffffff", "shadow": shadow});
    let pair = look_at_one(look);
    assert_eq!((pair.direct.layers, pair.over(0)), (1, 0));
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
                    [{"x": 0, "y": 6, "blur": 20, "spread": 0, "color": "#1d243340"}]}),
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
fn cards_that_fill_a_row_need_no_layer_for_it() {
    for (color, layers) in [("#1d243340", 0), ("#1d2433", 6)] {
        let shadow = json!([{"x": 0, "y": 4, "blur": 12, "spread": 0, "color": color}]);
        let row = json!({"fill": "transparent", "clip": true});
        let mut nodes = vec![node("row", None, "frame", [20.0, 20.0, 288.0, 100.0], row)];
        nodes.extend((0..3).map(|i| {
            let look = json!({"fill": "#ffffff", "radius": 12, "shadow": shadow});
            let bounds = [20.0 + 104.0 * i as f32, 20.0, 80.0, 100.0];
            node(&format!("card{i}"), Some("row"), "frame", bounds, look)
        }));
        let pair = look(nodes);
        // Strong ones keep their filter, each in a layer that cuts it.
        assert_eq!((pair.layered.layers, pair.direct.layers), (4, layers));
        assert!(pair.over(8) < 100, "{color}: {}", pair.over(8));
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
