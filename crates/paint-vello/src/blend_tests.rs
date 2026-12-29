//! Blend modes in random designs, held against the formulas of CSS, and who is whose group.
use crate::direct_random_tests::{design, resources};
use crate::lod_tests::Rng;
use crate::tests::{node, scene};
use crate::{encode_prepared, CpuShelf, EncodeOptions, Prepared, Resources};
use serde_json::{json, Value};
use vello_common::kurbo::Affine;
use vello_common::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext};

#[path = "../tests/backends/css_blending.rs"]
mod css_blending;
use css_blending::{blend, bytes, straight, MODES};

const SIZE: (u16, u16) = (200, 160);

fn draw(nodes: &[Value], scale: f64, direct: bool, resources: &mut Resources) -> Vec<u8> {
    let scene = scene(nodes.to_vec(), 400.0, 300.0);
    let prepared = Prepared::new(&scene);
    let all = &mut || true;
    prepared.make(&scene.nodes, resources, &mut CpuShelf, None, all);
    let mut context = RenderContext::new(SIZE.0, SIZE.1);
    let options = EncodeOptions {
        direct,
        ..EncodeOptions::default()
    };
    let camera = Affine::scale(scale);
    encode_prepared(&mut context, &scene, &prepared, resources, camera, options);
    context.flush();
    let mut pixmap = Pixmap::new(SIZE.0, SIZE.1);
    context.render(&mut pixmap, &mut vello_cpu::Resources::new());
    pixmap.take_rgba8(ImageAlphaType::AlphaPremultiplied)
}

/// The last thing of a design, in the last frame of the last frame and so on, blends with all that was
/// painted before it. Drawn without it, and it alone in frames that only clip, the design says what
/// that has to give, along every edge as well.
#[test]
fn what_is_painted_last_meets_everything_before_it() {
    let mut resources = resources();
    let (mut deep, mut all, mut far, mut worst) = (0, 0, 0, 0.0_f64);
    let seeds = match std::env::var("SEEDS") {
        Ok(range) => {
            let (from, to) = range.split_once("..").expect("SEEDS=from..to");
            from.parse().unwrap()..to.parse().unwrap()
        }
        Err(_) => 0..160,
    };
    for seed in seeds {
        let mut rng = Rng::new(20_000 + seed);
        let scale = rng.range(0.4, 2.0);
        let mut nodes = design(&mut rng, scale, false, false, Vec::new());
        // Many of one that is almost nothing: they round, each of them, to something else in a layer.
        nodes.retain(|n| !n["id"].as_str().unwrap().contains('-'));
        // From the root to the last frame. Strokes come after what is in a frame, and a frame with an
        // opacity is a group.
        let mut chain = vec![0];
        while let Some(last) = last_child(&nodes, *chain.last().unwrap()) {
            chain.push(last);
        }
        if nodes[*chain.last().unwrap()]["kind"] != "frame" {
            chain.pop();
        }
        for &i in &chain {
            let look = nodes[i].as_object_mut().unwrap();
            look.remove("stroke");
            look["opacity"] = json!(1);
            look["fill"] = json!(["transparent", "#ffffffe0", "#f0c08040"][seed as usize % 3]);
        }
        deep = deep.max(chain.len());
        let parent = nodes[*chain.last().unwrap()].clone();
        let side = |key: &str| parent["bounds"][key].as_f64().unwrap();
        let place = [
            side("x") - 5.0,
            side("y") + 0.2 * side("height"),
            0.8 * side("width") + 5.0,
            side("height"),
        ];
        let mode = MODES[1 + seed as usize % 16];
        let ink = |mode: &str| {
            let look = json!({"fill":"#4f9ad8c0","radius":14,"blendMode":mode,"stroke":
                {"color":["#e0a020","#e0a020","#e0a020","#e0a020"],"width":[3,3,3,3],"align":"inside"}});
            let id = parent["id"].as_str().unwrap();
            node("ink", Some(id), "rectangle", place.map(|v| v as f32), look)
        };
        let mut alone: Vec<Value> = chain.iter().map(|&i| nodes[i].clone()).collect();
        for frame in &mut alone {
            frame["fill"] = json!("transparent");
            frame.as_object_mut().unwrap().remove("shadow");
        }
        alone.push(ink("normal"));
        let direct = seed % 3 == 0;
        let ground = draw(&nodes, scale, direct, &mut resources);
        let alone = draw(&alone, scale, direct, &mut resources);
        nodes.push(ink(mode));
        let drawn = draw(&nodes, scale, direct, &mut resources);
        let pixels = |all: &[u8]| all.as_chunks::<4>().0.to_vec();
        let without = pixels(&ground).into_iter().zip(pixels(&alone));
        for ((ground, ink), drawn) in without.zip(pixels(&drawn)) {
            all += 1;
            let expected = bytes(blend(mode, straight(ground), straight(ink)));
            let off = (0..4).map(|k| (f64::from(drawn[k]) - expected[k]).abs());
            let off = off.fold(0.0, f64::max);
            // Some make a lot of what rounding leaves.
            let most = match mode {
                "color-dodge" | "color-burn" | "saturation" => 40.0,
                _ => 8.0,
            };
            far += usize::from(off > most);
            worst = worst.max(off);
            if off > most && std::env::var_os("SHOW").is_some() {
                println!("seed {seed}, {mode}: {drawn:?}, not {expected:.0?}; {ground:?} {ink:?}");
            }
        }
    }
    println!("{far} of {all} pixels, {worst:.1} at most");
    assert!(deep >= 4, "{deep}");
    // Where several things end at the edge of one frame: without a layer for all of them, each lets a
    // little of what is below it through.
    assert!(
        far * 4000 <= all,
        "{far} of {all} pixels, {worst:.1} at most"
    );
}

fn last_child(nodes: &[Value], i: usize) -> Option<usize> {
    let id = &nodes[i]["id"];
    nodes.iter().rposition(|n| n["parentId"] == *id)
}

/// A phone screen: a frame with `fill`, a card in it and a badge in that which blends.
fn screen(fill: &str, card: &str, badge: Value) -> Vec<Value> {
    let bounds = [[0.0, 0.0, 300.0, 200.0], [20.0, 20.0, 200.0, 100.0]];
    let wrap = json!({"clip":true});
    let mut look = json!({"fill":"#ffcc00"});
    look.as_object_mut()
        .unwrap()
        .extend(badge.as_object().unwrap().clone());
    vec![
        node(
            "frame",
            None,
            "frame",
            bounds[0],
            json!({"clip":true,"fill":fill}),
        ),
        node(
            "before",
            Some("frame"),
            "rectangle",
            bounds[1],
            json!({"fill":"#2040a0"}),
        ),
        node(
            "card",
            Some("frame"),
            "frame",
            bounds[1],
            json!({"clip":true,"fill":card}),
        ),
        node(
            "wrap",
            Some("card"),
            "frame",
            [30.0, 10.0, 60.0, 60.0],
            wrap,
        ),
        node(
            "badge",
            Some("wrap"),
            "rectangle",
            [10.0, 0.0, 60.0, 60.0],
            look,
        ),
        node(
            "after",
            Some("frame"),
            "rectangle",
            bounds[1],
            json!({"fill":"#00000010"}),
        ),
    ]
}

/// The layers of `nodes`, and of them those of nodes that are one picture.
fn layers(nodes: Vec<Value>, options: EncodeOptions) -> (usize, usize) {
    let scene = scene(nodes, 300.0, 200.0);
    let mut context = RenderContext::new(300, 200);
    let mut resources = Resources::new();
    let prepared = Prepared::new(&scene);
    let camera = Affine::scale(1.0);
    let of = (&scene, &prepared);
    let stats = encode_prepared(&mut context, of.0, of.1, &mut resources, camera, options);
    (stats.layers, stats.opacity_layers)
}

/// The layer that keeps the board out is no larger than it has to be, and there is none that nobody
/// needs.
#[test]
fn a_blended_node_has_one_layer_and_the_box_that_ends_it_another() {
    let direct = EncodeOptions {
        direct: true,
        ..EncodeOptions::default()
    };
    let multiply = || json!({"blendMode":"multiply"});
    // The card hides what is behind it: the frame has nothing to do with it.
    assert_eq!(
        layers(screen("#ffffff", "#f0f0f0", multiply()), direct),
        (2, 1)
    );
    // The frame does so for the card.
    let glass = "#f0f0f080";
    assert_eq!(layers(screen("#ffffff", glass, multiply()), direct), (2, 1));
    // Nothing hides the board: the frame is a group.
    let sheer = "#ffffff80";
    assert_eq!(layers(screen(sheer, glass, multiply()), direct), (2, 2));
    // Nothing blends.
    for badge in [json!({}), json!({"blendMode":"normal"})] {
        assert_eq!(layers(screen(sheer, glass, badge), direct), (0, 0));
    }
    // It is hidden, or too small to be more than a color.
    let mut hidden = multiply();
    hidden["hidden"] = json!(true);
    assert_eq!(layers(screen(sheer, glass, hidden), direct), (0, 0));
    let far = EncodeOptions {
        collapse_below_px: 61.0,
        lod_scale: 1.0,
        ..direct
    };
    assert_eq!(layers(screen(sheer, glass, multiply()), far), (0, 0));
    // What a list blends over a fill that hides everything stays in its box, and is no group.
    let list = |bottom: &str| {
        let fill = json!([{"type":"solid","color":"#20a0ff","blendMode":"multiply"}]);
        // Where no clip cuts it: one that does is a layer more.
        let place = json!({"x":40,"y":30,"width":20,"height":20});
        json!({"fill":bottom,"extraFills":fill,"bounds":place})
    };
    assert_eq!(
        layers(screen(sheer, glass, list("#ffcc00")), direct),
        (2, 0)
    );
    assert_eq!(
        layers(screen(sheer, glass, list("#ffcc0080")), direct),
        (2, 1)
    );
}

/// What does not blend looks in an open frame as in any other, along its edge as well: the things in it
/// that follow each other are cut as one.
#[test]
fn an_open_frame_cuts_what_does_not_blend_as_one() {
    let mut resources = resources();
    let nodes = |mode: &str| {
        let round = json!({"clip":true,"radius":30});
        let place = [10.3, 10.6, 120.0, 90.0];
        let full = |id: &str, look: Value| node(id, Some("open"), "rectangle", place, look);
        let badge = json!({"fill":"#ffcc00","blendMode":mode});
        vec![
            node(
                "frame",
                None,
                "frame",
                [0.0, 0.0, 200.0, 160.0],
                json!({"fill":"#ffffff80"}),
            ),
            node("open", Some("frame"), "frame", place, round),
            full("white", json!({"fill":"#ffffff"})),
            full("dark", json!({"fill":"#101418"})),
            node(
                "badge",
                Some("open"),
                "rectangle",
                [60.0, 40.0, 20.0, 20.0],
                badge,
            ),
        ]
    };
    for direct in [false, true] {
        let [plain, blended] =
            ["normal", "multiply"].map(|mode| draw(&nodes(mode), 1.0, direct, &mut resources));
        let pixels = plain.chunks(4).zip(blended.chunks(4)).enumerate();
        let mut inside = 0;
        for (at, (plain, blended)) in pixels {
            let (x, y) = (at % 200, at / 200);
            if (60..80).contains(&x) && (40..60).contains(&y) {
                inside += usize::from(plain != blended);
                continue;
            }
            let off = plain.iter().zip(blended).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(
                off.unwrap() <= 2,
                "{direct} at {x}, {y}: {plain:?} {blended:?}"
            );
        }
        assert_eq!(inside, 400);
    }
}

/// Also below something whose fills blend with nothing but one another: its shadow has no part in that.
#[test]
fn what_a_shadow_blends_with_is_drawn_as_the_layers_do() {
    let mut resources = resources();
    let blurred = json!([{"x":0,"y":6,"blur":18,"spread":0,"inset":false,"color":"#c0804060"}]);
    let look = json!({"fill":"#406080","radius":12,"shadow":blurred});
    let ground = json!({"fill":"#302010"});
    let card = [30.0, 30.0, 90.0, 70.0];
    let nodes = vec![
        node("root", None, "frame", [0.0, 0.0, 200.0, 160.0], ground),
        node("card", Some("root"), "rectangle", card, look),
    ];
    let dodge = json!([{"x":-150,"y":0,"blur":0,"spread":0,"inset":false,"color":"#e0e0e0",
        "blendMode":"color-dodge"}]);
    let over = json!([{"type":"solid","color":"#808080","blendMode":"multiply"}]);
    let boxed = json!({"fill":"#ffffff","extraFills":over,"shadow":dodge});
    let own = json!({"viewBox":[0,0,24,24],"parts":[{"d":"M0 0h24v24H0z"}],"fill":"#ffffff",
        "extraFills":over,"shadow":dodge});
    let place = [160.0, 10.0, 130.0, 130.0];
    for (kind, look) in [("rectangle", boxed), ("vector", json!({ "vector": own }))] {
        let thing = node("it", Some("root"), kind, place, look);
        let all = [nodes.clone(), vec![thing]].concat();
        let layered = draw(&all, 1.0, false, &mut resources);
        assert_ne!(layered, draw(&nodes, 1.0, false, &mut resources), "{kind}");
        assert_eq!(layered, draw(&all, 1.0, true, &mut resources), "{kind}");
    }
    // A card has its shadow computed, which is close to that of the filter, but not the same.
    let layered = draw(&nodes, 1.0, false, &mut resources);
    assert_ne!(layered, draw(&nodes, 1.0, true, &mut resources));
}
