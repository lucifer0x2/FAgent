//! Fills that blend, in the picture of the glass that they are over ([`Prepared::for_board`]), against the layers
//! that they have otherwise.
use crate::direct_random_tests::as_the_board;
use crate::tests::{node, scene};
use crate::{
    encode_prepared, CpuShelf, EncodeOptions, EncodeStats, PaintScene, Prepared, Resources,
};
use serde_json::{json, Value};
use vello_common::kurbo::{Affine, Rect};
use vello_common::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext};

/// Of the pictures: what is drawn has their pixels.
const SCALE: f64 = 2.0;
const SIZE: (u16, u16) = (400, 300);

const MODES: [&str; 16] = [
    "multiply",
    "screen",
    "overlay",
    "darken",
    "lighten",
    "color-dodge",
    "color-burn",
    "hard-light",
    "soft-light",
    "difference",
    "exclusion",
    "hue",
    "saturation",
    "color",
    "luminosity",
    "plus-lighter",
];

/// A frame of 200 × 150 with boxes of several colors, and `over` in it.
fn page(root: Value, over: Vec<Value>) -> PaintScene {
    let mut nodes = vec![node("f", None, "frame", [0.0, 0.0, 200.0, 150.0], root)];
    let colors = ["#e8734a", "#101418", "#2f9e77", "#ffcc00", "#8f5fd0"];
    nodes.extend(colors.iter().enumerate().map(|(i, color)| {
        let at = [15.0 + 38.0 * i as f32, 20.0, 30.0, 110.0];
        node(
            &format!("box{i}"),
            Some("f"),
            "rectangle",
            at,
            json!({"fill": color}),
        )
    }));
    nodes.extend(over);
    scene(nodes, 200.0, 150.0)
}

fn root() -> Value {
    json!({"fill": "#6b7fa8", "clip": true})
}

/// Fills as those of a glass: one that blends, and a plain one over it.
fn tinted(mode: &str, effect: Value) -> Value {
    json!({"fill": "#ffffff00", "radius": 14, "effects": [effect], "extraFills": [
        {"type": "solid", "color": "#e8a15ec0", "blendMode": mode},
        {"type": "solid", "color": "#ffffff26"}]})
}

fn frosted() -> Value {
    json!({"type": "glass", "radius": 5, "depth": 10})
}

const PLACE: [f32; 4] = [30.0, 30.0, 140.0, 80.0];

fn glass(parent: &str, look: Value) -> Value {
    node("glass", Some(parent), "frame", PLACE, look)
}

/// `scene` with its pictures, on the desktop's board or as everywhere else.
fn drawn(scene: &PaintScene, for_board: bool) -> (Vec<u8>, EncodeStats) {
    let prepared = match for_board {
        true => Prepared::for_board(scene),
        false => Prepared::new(scene),
    };
    let mut resources = Resources::new();
    let all = &mut || true;
    prepared.make(&scene.nodes, &mut resources, &mut CpuShelf, None, all);
    drawn_with(scene, &prepared, for_board)
}

/// With the pictures that there are.
fn drawn_with(scene: &PaintScene, prepared: &Prepared, for_board: bool) -> (Vec<u8>, EncodeStats) {
    let mut resources = Resources::new();
    let options = EncodeOptions {
        viewport: Some(Rect::new(0.0, 0.0, SIZE.0.into(), SIZE.1.into())),
        direct: for_board,
        ..as_the_board(SCALE)
    };
    let mut context = RenderContext::new(SIZE.0, SIZE.1);
    let camera = Affine::scale(SCALE);
    let stats = encode_prepared(
        &mut context,
        scene,
        prepared,
        &mut resources,
        camera,
        options,
    );
    context.flush();
    let mut pixmap = Pixmap::new(SIZE.0, SIZE.1);
    context.render(&mut pixmap, &mut vello_cpu::Resources::new());
    (pixmap.take_rgba8(ImageAlphaType::Alpha), stats)
}

/// How far the two are apart at most, inside of the box of the glass and everywhere.
fn apart(scene: &PaintScene) -> (u8, u8, [usize; 2]) {
    let ((layered, before), (filled, after)) = (drawn(scene, false), drawn(scene, true));
    let inside = Rect::new(31.5, 31.5, 168.5, 108.5);
    let (mut most, mut all) = (0, 0);
    for (i, (a, b)) in layered.chunks(4).zip(filled.chunks(4)).enumerate() {
        let far = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        let at = |i: usize| (i as f64 + 0.5) / SCALE;
        let width = usize::from(SIZE.0);
        // Its corners are round.
        let (x, y) = (at(i % width), at(i / width));
        let corner = (x < 45.0 || x > 155.0) && (y < 45.0 || y > 95.0);
        if inside.contains((x, y)) && !corner {
            most = most.max(far);
        }
        all = all.max(far);
    }
    (most, all, [before.layers, after.layers])
}

#[test]
fn every_mode_looks_the_same_in_the_picture_of_a_glass() {
    for effect in [frosted(), json!({"type": "backdrop-blur", "radius": 5})] {
        for mode in MODES {
            let scene = page(root(), vec![glass("f", tinted(mode, effect.clone()))]);
            let (inside, all, [before, after]) = apart(&scene);
            println!(
                "{mode} over {}: {inside}, {all}; {before} to {after} layers",
                effect["type"]
            );
            if effect["type"] != "glass" && matches!(mode, "color-dodge" | "saturation") {
                assert_eq!((inside, all, before), (0, 0, after), "{mode} stays a layer");
                continue;
            }
            // Two pictures round where one does, and that of a plain blur has few pixels.
            let most = if effect["type"] == "glass" { 2 } else { 4 };
            assert!(inside <= most, "{mode}: {inside}");
            // Along the outline three fills covered a part of each pixel, now one does. Some modes make more of that.
            let steep = matches!(mode, "saturation" | "plus-lighter");
            assert!(all <= if steep { 96 } else { 40 }, "{mode}: {all}");
            assert!(before >= 2, "{mode}: {before}");
            assert_eq!(after, 0, "{mode}: neither the fill nor its frame needs one");
        }
    }
}

#[test]
fn a_glass_in_a_glass_has_what_is_under_it_with_its_fills() {
    let inner = json!({"fill": "#ffffff00", "radius": 8, "effects": [frosted()], "extraFills": [
        {"type": "solid", "color": "#3d6bd9a0", "blendMode": "luminosity"}]});
    let nodes = vec![
        glass("f", tinted("overlay", frosted())),
        node(
            "inner",
            Some("glass"),
            "frame",
            [60.0, 50.0, 70.0, 40.0],
            inner,
        ),
    ];
    let (inside, all, [before, after]) = apart(&page(root(), nodes));
    println!("{inside}, {all}; {before} to {after} layers");
    // The outline of the inner one is inside too.
    assert!(inside <= 40 && all <= 64, "{inside}, {all}");
    assert!(before >= 3 && after == 0, "{before}, {after}");
}

/// Where something shows through what is behind the glass, what blends would meet less in the picture than on the board.
#[test]
fn fills_stay_layers_where_the_picture_does_not_have_all_they_meet() {
    let look = || tinted("overlay", frosted());
    let group = |look: Value| {
        let place = [10.0, 10.0, 180.0, 130.0];
        vec![
            node("g", Some("f"), "frame", place, look),
            glass("g", look_of("overlay")),
        ]
    };
    fn look_of(mode: &str) -> Value {
        tinted(mode, frosted())
    }
    let faded = json!({"opacity": 0.6});
    let masked = json!({"mask": {"type": "linear", "stops": [[0, "#000000"], [1, "#00000000"]]}});
    let mixed = json!({"blendMode": "multiply", "fill": "#ffffff80"});
    let clear = json!({"type": "glass", "radius": 0, "depth": 10});
    let growing = json!({"type": "backdrop-blur", "radius": [0, 12]});
    let mut own = look();
    own["opacity"] = json!(0.7);
    let mut painted = look();
    painted["extraFills"][1] =
        json!({"type": "linear", "stops": [[0, "#ffffff40"], [1, "#ffffff00"]]});
    let open = json!({"fill": "#6b7fa8"});
    let mut beyond = vec![glass("f", look())];
    beyond[0]["bounds"] = json!({"x": 100, "y": 30, "width": 140, "height": 80});
    for (name, root, nodes) in [
        ("in a faded group", root(), group(faded)),
        ("in a masked group", root(), group(masked)),
        ("in a group that blends", root(), group(mixed)),
        (
            "over a frame that lets something through",
            json!({"fill": "#6b7fa8c0", "clip": true}),
            vec![glass("f", look())],
        ),
        (
            "over a frame without a fill",
            json!({"clip": true}),
            vec![glass("f", look())],
        ),
        (
            "clear in the middle",
            root(),
            vec![glass("f", tinted("overlay", clear))],
        ),
        (
            "clear at one end",
            root(),
            vec![glass("f", tinted("overlay", growing))],
        ),
        ("with a gradient", root(), vec![glass("f", painted)]),
        ("beyond its frame", open, beyond),
    ] {
        let scene = page(root, nodes);
        let prepared = Prepared::for_board(&scene);
        let i = scene.nodes.iter().position(|n| n.id == "glass").unwrap();
        assert!(!prepared.effects.has_fills(i), "{name}");
        let (layered, filled) = (drawn(&scene, false).1, drawn(&scene, true).1);
        assert!(layered.layers > 0 && filled.layers > 0, "{name}");
    }
    // Its own opacity is that of the picture as well.
    let (inside, _, [_, after]) = apart(&page(root(), vec![glass("f", own)]));
    println!("faded itself: {inside}, {after} layers");
    assert!(inside <= 3, "{inside}");
}

/// Exports, covers and the web viewer.
#[test]
fn only_a_board_has_them_in_the_picture() {
    let scene = page(root(), vec![glass("f", tinted("overlay", frosted()))]);
    let i = scene.nodes.iter().position(|n| n.id == "glass").unwrap();
    assert!(!Prepared::new(&scene).effects.has_fills(i));
    assert!(!Prepared::from_nodes(&scene.nodes).effects.has_fills(i));
    assert!(Prepared::for_board(&scene).effects.has_fills(i));
    // Plain ones are for all.
    let plain = page(root(), vec![glass("f", tinted("normal", frosted()))]);
    assert!(Prepared::new(&plain).effects.has_fills(i));
}

#[test]
fn another_color_makes_another_picture() {
    let with = |color: &str| {
        let mut look = tinted("overlay", frosted());
        look["extraFills"][0]["color"] = json!(color);
        page(root(), vec![glass("f", look)])
    };
    let (old, new) = (with("#e8a15ec0"), with("#2456d6c0"));
    let last = Prepared::for_board(&old);
    let mut resources = Resources::new();
    let all = &mut || true;
    last.make(&old.nodes, &mut resources, &mut CpuShelf, None, all);
    let next = Prepared::for_board(&new);
    next.follow(&new.nodes, &last, &old.nodes);
    // The old one stands in, and is replaced.
    assert!(next.picture_bytes() > 0);
    let making = next.make(&new.nodes, &mut resources, &mut CpuShelf, None, all);
    assert_eq!(making.shown.len(), 1);
    let (old, new) = (drawn(&old, true).0, drawn(&new, true).0);
    let far = old.iter().zip(&new).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(far.unwrap() > 40, "{far:?}");
}

/// Its glass has other pictures there than on the board, and may be in both views at once.
#[test]
fn a_pattern_that_repeats_a_glass_blends_its_fills() {
    let pattern = |id: &str| json!({"type": "pattern", "nodeId": id, "scale": 0.5});
    let tiles = |fill: Value| {
        let place = [0.0, 90.0, 200.0, 60.0];
        node(
            "tiles",
            Some("f"),
            "rectangle",
            place,
            json!({"fill": fill}),
        )
    };
    let card = |parent: &str| {
        let place = [20.0, 10.0, 160.0, 70.0];
        let look = json!({"fill": "#6b7fa8", "clip": true});
        node("card", Some(parent), "frame", place, look)
    };
    let own = |parent: &str| {
        let look = tinted("luminosity", frosted());
        node(
            "glass",
            Some(parent),
            "frame",
            [40.0, 20.0, 100.0, 50.0],
            look,
        )
    };
    let mut inner = card("f");
    inner["id"] = json!("outer");
    for (name, nodes) in [
        (
            "the frame around it",
            vec![card("f"), own("card"), tiles(pattern("card"))],
        ),
        (
            "the glass itself",
            vec![card("f"), own("card"), tiles(pattern("glass"))],
        ),
        (
            "something around that",
            vec![inner, card("outer"), own("card"), tiles(pattern("outer"))],
        ),
        (
            "one that is painted with it",
            vec![card("f"), own("card"), tiles(pattern("dot")), {
                let place = [2.0, 2.0, 12.0, 12.0];
                node(
                    "dot",
                    Some("f"),
                    "rectangle",
                    place,
                    json!({"fill": pattern("card")}),
                )
            }],
        ),
    ] {
        let scene = page(root(), nodes);
        let (as_ever, on_the_board) = (drawn(&scene, false).0, drawn(&scene, true).0);
        let far = as_ever
            .iter()
            .zip(&on_the_board)
            .map(|(a, b)| a.abs_diff(*b));
        let most = far.max().unwrap();
        println!("{name}: {most}");
        assert!(most <= 4, "{name}: {most}");
    }
    // Another glass keeps them in its picture.
    let mut other = own("f");
    other["id"] = json!("other");
    let scene = page(
        root(),
        vec![card("f"), own("card"), tiles(pattern("card")), other],
    );
    let prepared = Prepared::for_board(&scene);
    let has = |id: &str| {
        prepared
            .effects
            .has_fills(scene.nodes.iter().position(|n| n.id == id).unwrap())
    };
    assert_eq!((has("glass"), has("other")), (false, true));
}

/// The mean color of what `pixels` have in the box, which is in px, without the edge of that.
fn mean(pixels: &[u8], [x, y, width, height]: [f32; 4]) -> [f64; 3] {
    let range = |from: f32, length: f32| {
        let at = |v: f32| (f64::from(v) * SCALE) as usize;
        at(from + 0.3 * length)..at(from + 0.7 * length)
    };
    let (rows, columns) = (range(y, height), range(x, width));
    let count = (rows.len() * columns.len()) as f64;
    let mut sum = [0.0; 3];
    for (row, column) in rows.flat_map(|row| columns.clone().map(move |column| (row, column))) {
        let pixel = &pixels[4 * (row * usize::from(SIZE.0) + column)..];
        sum.iter_mut()
            .zip(pixel)
            .for_each(|(sum, value)| *sum += f64::from(*value) / count);
    }
    sum
}

fn far(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max)
}

/// Until the picture of a glass is there, however it came to be without: it looks about as it will, and never like a
/// plate in the color of its fill.
#[test]
fn a_glass_without_its_picture_is_no_plate() {
    for (color, mode) in [
        ("#ffffff", "overlay"),
        ("#ffffff80", "overlay"),
        ("#e8a15e", "luminosity"),
        ("#101418", "multiply"),
    ] {
        let at = |place: [f32; 4]| {
            let look = json!({"fill": "#ffffff00", "radius": 14, "effects": [frosted()],
                "extraFills": [{"type": "solid", "color": color, "blendMode": mode}]});
            page(root(), vec![node("glass", Some("f"), "frame", place, look)])
        };
        // It is added, and then moved and resized from one commit to the next, with no time for any picture.
        let places = [
            PLACE,
            [31.0, 30.0, 140.0, 80.0],
            [36.0, 34.0, 140.0, 80.0],
            [36.0, 34.0, 152.0, 92.0],
            [36.0, 34.0, 100.0, 60.0],
        ];
        let first = at(places[0]);
        let mut last = (Prepared::for_board(&first), first);
        let plate = crate::color::parse(color).unwrap().to_rgba8();
        let plate = [plate.r, plate.g, plate.b].map(f64::from);
        let check =
            |name: &str, place: [f32; 4], prepared: &Prepared, scene: &PaintScene, near: f64| {
                let whole = mean(&drawn(scene, false).0, place);
                let seen = mean(&drawn_with(scene, prepared, true).0, place);
                println!("{color} by {mode}, {name}: {seen:.0?}, then {whole:.0?}");
                assert!(
                    far(seen, whole) <= near,
                    "{color} by {mode}, {name}: {seen:?}, {whole:?}"
                );
                assert!(
                    far(seen, plate) > 40.0 || far(whole, plate) < 60.0,
                    "{name}: a plate"
                );
            };
        // The fill is left out: it is what is behind it, sharp.
        check("added", places[0], &last.0, &last.1, 150.0);
        let bare = drawn_with(
            &page(root(), vec![]),
            &Prepared::new(&page(root(), vec![])),
            true,
        )
        .0;
        assert!(
            far(
                mean(&drawn_with(&last.1, &last.0, true).0, PLACE),
                mean(&bare, PLACE)
            ) < 2.0
        );
        let all = &mut || true;
        let nodes = last.1.nodes.clone();
        last.0
            .make(&nodes, &mut Resources::new(), &mut CpuShelf, None, all);
        check("made", places[0], &last.0, &last.1, 8.0);
        for place in &places[1..] {
            let scene = at(*place);
            let next = Prepared::for_board(&scene);
            next.follow(&scene.nodes, &last.0, &last.1.nodes);
            check(&format!("at {place:?}"), *place, &next, &scene, 60.0);
            last = (next, scene);
        }
        // Its frame was out of view.
        last.0.drop_pictures();
        check("dropped", places[4], &last.0, &last.1, 150.0);
    }
}
