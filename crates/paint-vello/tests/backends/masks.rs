//! `mask` and `isMask`. What is expected is multiplied here, pixel by pixel, from pictures of what is
//! masked and of the mask, each drawn for itself without a mask.
use crate::blur::{shown, text, Shown, HOLES, SKY};
use crate::css_blending::{blend, bytes, straight};
use crate::support::{both, cpu, node, Pixels, PARITY};
use fagent_paint_vello::vello_common::kurbo::{Affine, Rect};
use fagent_paint_vello::EncodeOptions;
use serde_json::{json, Value};

const SIZE: (u16, u16) = (160, 120);
const ALL: [f64; 4] = [0.0, 0.0, 160.0, 120.0];

fn frame(look: Value) -> Value {
    node("frame", None, "frame", ALL, look)
}

fn at(nodes: &[Value], zoom: f64, direct: bool) -> Shown {
    let picture = shown(nodes.to_vec(), zoom);
    let options = EncodeOptions {
        direct,
        ..picture.options
    };
    Shown { options, ..picture }
}

fn size(zoom: f64) -> (u16, u16) {
    (
        (f64::from(SIZE.0) * zoom) as u16,
        (f64::from(SIZE.1) * zoom) as u16,
    )
}

/// `nodes` alone in a frame without a look.
fn alone(nodes: &[Value], zoom: f64) -> Pixels {
    let mut all = vec![frame(json!({}))];
    all.extend_from_slice(nodes);
    cpu(&at(&all, zoom, false), size(zoom))
}

type Factor = fn([u8; 4]) -> f64;

fn alpha(pixel: [u8; 4]) -> f64 {
    f64::from(pixel[3]) / 255.0
}

fn luminance(pixel: [u8; 4]) -> f64 {
    let [r, g, b, _] = pixel.map(f64::from);
    (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0
}

/// `over`, as far as `mask` lets it through, on `under`.
fn put(over: &Pixels, mask: Option<(&Pixels, Factor)>, under: &Pixels) -> Vec<[f64; 4]> {
    let pixels = |all: &Pixels| all.rgba.as_chunks::<4>().0.to_vec();
    let parts = pixels(over).into_iter().zip(pixels(under)).enumerate();
    let mask = mask.map(|(mask, factor)| (pixels(mask), factor));
    let put = |(i, (over, under)): (usize, ([u8; 4], [u8; 4]))| {
        let through = mask.as_ref().map_or(1.0, |(mask, factor)| factor(mask[i]));
        let over = over.map(|v| f64::from(v) * through);
        std::array::from_fn(|k| over[k] + f64::from(under[k]) * (1.0 - over[3] / 255.0))
    };
    parts.map(put).collect()
}

/// How far a picture may be from the product: what is multiplied was rounded to 8 bits before, twice or
/// three times, and direct drawing may be off by as much again.
fn most(direct: bool) -> f64 {
    match direct {
        true => 4.0,
        false => 2.5,
    }
}

/// Fails where `drawn` is further than `most` from `expected`, but for `few` pixels.
#[track_caller]
fn near(what: &str, drawn: &Pixels, expected: &[[f64; 4]], most: f64, few: usize) {
    let pixels = drawn.rgba.as_chunks::<4>().0.iter().zip(expected);
    let off = pixels.map(|(drawn, expected)| {
        let off = (0..4).map(|k| (f64::from(drawn[k]) - expected[k]).abs());
        off.fold(0.0, f64::max)
    });
    let off: Vec<f64> = off.collect();
    let far = off.iter().filter(|off| **off > most).count();
    let worst = off.iter().copied().fold(0.0, f64::max);
    let place = off.iter().position(|off| *off > most).unwrap_or(0);
    println!("{what}: {worst:.2} of 255 at most, {far} over {most}");
    let (x, y) = (place as u32 % drawn.width, place as u32 / drawn.width);
    let there = (drawn.at(x, y), expected[place]);
    assert!(
        far <= few,
        "{what}: {far} over {most}, {worst:.1} at most; at {x}, {y} {there:.1?}"
    );
}

/// Cards with shadows, strokes and texts, some of them over the edges of `parent`.
fn list(parent: &str) -> Vec<Value> {
    let mut nodes = Vec::new();
    for (i, color) in ["#ff2d55", "#34c759", "#ffcc00"].iter().enumerate() {
        let y = -6.0 + 42.0 * i as f64;
        let line = "#13182a";
        let look = json!({"fill":"#ffffff","radius":9,"shadow":[{"y":3,"blur":9,"color":"#13182a66"}],
            "stroke":{"color":[line,line,line,line],"width":[1.5,1.5,1.5,1.5],"align":"center"}});
        let id = |of: &str| format!("{parent}-{of}{i}");
        nodes.extend([
            node(
                &id("card"),
                Some(parent),
                "frame",
                [14.0, y, 160.0, 34.0],
                look,
            ),
            node(
                &id("dot"),
                Some(&id("card")),
                "rectangle",
                [22.0, y + 7.0, 20.0, 20.0],
                json!({"fill":color,"radius":6}),
            ),
            text(
                &id("title"),
                &id("card"),
                [50.0, y + 8.0],
                "Swim lane 4",
                13.0,
            ),
        ]);
    }
    nodes
}

/// Something with alpha of its own, over most of the frame.
fn field(parent: &str) -> Value {
    let paint = json!({"type":"linear","angle":115,
        "stops":[[0,"#ffd36b"],[0.45,"#e0567ab0"],[1,"#1d3f8f"]]});
    node(
        "field",
        Some(parent),
        "rectangle",
        [6.0, 8.0, 140.0, 100.0],
        json!({"fill":paint}),
    )
}

/// Every paint a mask can be, over a list that is larger than its frame and over one that ends there.
#[test]
fn a_node_is_seen_through_the_alpha_of_its_mask() {
    let fade = json!([[0, "#0000"], [0.3, "#000"], [0.8, "#fff"], [1, "#fff0"]]);
    let ring = json!([[0, "#000000c0"], [0.5, "#0000"], [1, "#000"]]);
    let paints = [
        ("solid", json!("#0000ff80")),
        ("opaque", json!("#123")),
        ("fade", json!({"type":"linear","angle":180,"stops":fade})),
        (
            "radial",
            json!({"type":"radial","radius":[50,30],"stops":ring}),
        ),
        ("conic", json!({"type":"conic","stops":ring})),
        ("diamond", json!({"type":"diamond","stops":ring})),
        (
            "image",
            json!({"type":"image","assetId":HOLES,"fit":"cover"}),
        ),
        (
            "whole",
            json!({"type":"image","assetId":HOLES,"fit":"contain","opacity":0.7}),
        ),
        (
            "tiles",
            json!({"type":"image","assetId":HOLES,"fit":"tile","scale":0.5}),
        ),
    ];
    let place = [20.0, 16.0, 110.0, 80.0];
    for ((name, paint), clip) in paints.iter().flat_map(|p| [(p, false), (p, true)]) {
        let of = |mask: Option<&Value>| {
            let mut look = json!({"clip":clip,"fill":"#dfe7f5"});
            if let Some(mask) = mask {
                look["mask"] = mask.clone();
            }
            let mut nodes = vec![node("list", Some("frame"), "frame", place, look)];
            nodes.extend(list("list"));
            nodes
        };
        let mask = node(
            "mask",
            Some("frame"),
            "rectangle",
            place,
            json!({"fill":paint}),
        );
        for zoom in [1.0, 1.5] {
            let (content, mask) = (
                alone(&of(None), zoom),
                alone(std::slice::from_ref(&mask), zoom),
            );
            let ground = alone(&[field("frame")], zoom);
            let expected = put(&content, Some((&mask, alpha)), &ground);
            for direct in [false, true] {
                let mut nodes = vec![frame(json!({})), field("frame")];
                nodes.extend(of(Some(paint)));
                let name = format!("mask-{name}-{clip}-{zoom}-{direct}");
                let drawn = both(&name, &at(&nodes, zoom, direct), size(zoom), PARITY);
                near(&name, &drawn, &expected, most(direct), 0);
            }
        }
    }
}

/// The nodes that mask, in colors whose luminance is something: each with what is in it.
fn masks() -> Vec<(&'static str, Vec<Value>)> {
    let icon = json!({"viewBox":[0,0,24,24],"fill":"#f2b84b","parts":[
        {"d":"M12 1l3 8h8l-6 5 2 9-7-5-7 5 2-9-6-5h8z"},
        {"d":"M4 21h16v2h-16z","fill":"#8fd0ff"}]});
    let fade =
        json!({"type":"linear","angle":90,"stops":[[0,"#000"],[0.5,"#ffd08080"],[1,"#fff"]]});
    let one = |name, kind: &str, bounds, look: Value| {
        (name, vec![node("mask", Some("frame"), kind, bounds, look)])
    };
    let place = [30.0, 20.0, 90.0, 70.0];
    let mut letters = text("mask", "frame", [24.0, 34.0], "MASK", 44.0);
    letters["fill"] = json!("#ffc864");
    let soft = |radius: f64| json!([{"type":"blur","radius":radius}]);
    let mut group = vec![node(
        "mask",
        Some("frame"),
        "frame",
        place,
        json!({"fill":"#ffffff66","radius":12,"clip":true}),
    )];
    group.push(node(
        "in-mask",
        Some("mask"),
        "rectangle",
        [20.0, 40.0, 60.0, 70.0],
        json!({"fill":"#ff8040","radius":20}),
    ));
    // White that leaves the black as it is, and a color that does not.
    let mut blending = vec![node(
        "mask",
        Some("frame"),
        "frame",
        place,
        json!({"fill":"#000000"}),
    )];
    for (id, y, mode) in [("multiply", 20.0, "multiply"), ("screen", 60.0, "screen")] {
        blending.push(node(
            id,
            Some("mask"),
            "rectangle",
            [30.0, y, 90.0, 24.0],
            json!({"fill":"#ffffff","opacity":if mode == "screen" { 0.6 } else { 1.0 },"blendMode":mode}),
        ));
    }
    vec![
        one(
            "round",
            "rectangle",
            place,
            json!({"fill":"#fff","radius":35}),
        ),
        one(
            "color",
            "frame",
            place,
            json!({"fill":"#4080c0","radius":[30,4,30,4]}),
        ),
        one("gradient", "rectangle", place, json!({"fill":fade})),
        one(
            "larger",
            "rectangle",
            [-20.0, -20.0, 200.0, 160.0],
            json!({"fill":fade}),
        ),
        one(
            "faint",
            "rectangle",
            place,
            json!({"fill":"#fff","opacity":0.4,"radius":10}),
        ),
        one(
            "soft",
            "rectangle",
            place,
            json!({"fill":"#c0e0ff","radius":20,"effects":soft(6.0)}),
        ),
        one(
            "shadow",
            "rectangle",
            place,
            json!({"fill":"#ffe0c0","shadow":[{"x":8,"y":8,"blur":10,"color":"#a0ffa0"}]}),
        ),
        one(
            "image",
            "image",
            place,
            json!({"assetId":HOLES,"fit":"cover","radius":14}),
        ),
        one(
            "icon",
            "vector",
            [40.0, 15.0, 80.0, 80.0],
            json!({"vector":icon}),
        ),
        ("text", vec![letters]),
        ("group", group),
        ("blending", blending),
    ]
}

/// Masks that are pictures themselves, or paint more than their box.
fn made_masks() -> Vec<(&'static str, Vec<Value>)> {
    let place = [30.0, 20.0, 90.0, 70.0];
    let one = |name, kind: &str, bounds, look: Value| {
        (name, vec![node("mask", Some("frame"), kind, bounds, look)])
    };
    let fade = json!({"type":"linear","angle":60,"stops":[[0,"#fff"],[1,"#204060"]]});
    let star = json!({"viewBox":[0,0,24,24],"fill":"none","stroke":{"color":fade,"width":4},
        "shadow":[{"x":6,"y":6,"blur":6,"color":"#a0ffa0"}],
        "parts":[{"d":"M12 1l3 8h8l-6 5 2 9-7-5-7 5 2-9-6-5h8z"}]});
    let pattern = json!({"extraFills":[{"type":"pattern","nodeId":"tile","gap":4}]});
    let mut tiles = one("pattern", "rectangle", place, pattern);
    let tile = json!({"fill":"#d0e0ff","radius":5,"opacity":0});
    let tile = node(
        "tile",
        Some("mask"),
        "rectangle",
        [40.0, 30.0, 12.0, 12.0],
        tile,
    );
    tiles.1.push(tile);
    // A disc without a star in it, a line that runs out, and words on an arc.
    let joined = json!({"viewBox":[0,0,24,24],"fill":fade.clone(),"parts":[
        {"d":"M12 1a11 11 0 1 0 0 22 11 11 0 1 0 0-22z"},
        {"d":"M12 5l2 5h5l-4 4 1 6-4-3-4 3 1-6-4-4h5z","op":"subtract"},
        {"d":"M2 10h20v4h-20z","op":"exclude"}]});
    let taper = json!({"viewBox":[0,0,24,24],"fill":"none","parts":[{"d":"M2 20C8 0 14 24 22 4"}],
        "stroke":{"color":"#ffe0a0","width":6,"cap":"round","taper":[1,0.1]}});
    let mut words = text("mask", "frame", [20.0, 10.0], "Along it", 30.0);
    words["fill"] = json!("#ffc864");
    words["textPath"] = json!({"path":"M0 80Q60 0 120 80","offset":0,
        "bounds":{"x":0,"y":0,"width":120,"height":80}});
    vec![
        one(
            "joined",
            "vector",
            [40.0, 15.0, 80.0, 80.0],
            json!({"vector":joined}),
        ),
        one(
            "taper",
            "vector",
            [30.0, 15.0, 90.0, 90.0],
            json!({"vector":taper}),
        ),
        ("words", vec![words]),
        one(
            "noise",
            "rectangle",
            place,
            json!({"extraFills":[{"type":"noise","size":6,"colors":["#ffffff","#4080c0"]}]}),
        ),
        tiles,
        one(
            "mesh",
            "rectangle",
            place,
            json!({"extraFills":[{"type":"mesh","points":[[0,0,"#fff"],[1,0,"#4080c080"],[0,1,"#ff8040"]]}]}),
        ),
        one(
            "texture",
            "rectangle",
            place,
            json!({"fill":"#c0e0ff","effects":[{"type":"texture","size":12,"radius":8}]}),
        ),
        one(
            "outline",
            "vector",
            [40.0, 15.0, 80.0, 80.0],
            json!({"vector":star}),
        ),
    ]
}

/// What the other packages added, seen through a mask: a pattern of something that is masked itself, a
/// texture, a mesh and an icon that casts a shadow.
fn made_content(parent: &str) -> Vec<Value> {
    let child =
        |id: &str, parent: &str, bounds, look| node(id, Some(parent), "frame", bounds, look);
    let icon = json!({"viewBox":[0,0,24,24],"fill":"#1d3f8f",
        "shadow":[{"x":4,"y":4,"blur":5,"color":"#d62456"}],
        "parts":[{"d":"M12 1l3 8h8l-6 5 2 9-7-5-7 5 2-9-6-5h8z"}]});
    let mesh =
        json!({"type":"mesh","points":[[0,0,"#ffd36b"],[1,0.2,"#e0567a"],[0.4,1,"#1d3f8f"]]});
    vec![
        child(
            "cell",
            parent,
            [20.0, 10.0, 16.0, 16.0],
            json!({"fill":"#ffcc00","opacity":0}),
        ),
        child(
            "hole",
            "cell",
            [22.0, 12.0, 12.0, 12.0],
            json!({"fill":"#fff","radius":6,"isMask":"alpha"}),
        ),
        child(
            "ink",
            "cell",
            [20.0, 10.0, 16.0, 16.0],
            json!({"fill":"#13182a"}),
        ),
        child(
            "wall",
            parent,
            [0.0, 0.0, 80.0, 120.0],
            json!({"extraFills":[{"type":"pattern","nodeId":"cell"}]}),
        ),
        child(
            "sheet",
            parent,
            [70.0, 6.0, 70.0, 50.0],
            json!({"extraFills":[mesh],
            "effects":[{"type":"texture","size":8,"radius":5}]}),
        ),
        node(
            "star",
            Some(parent),
            "vector",
            [70.0, 50.0, 60.0, 60.0],
            json!({"vector":icon}),
        ),
    ]
}

/// What is painted before and after the mask, and what is seen through it.
fn siblings(mask: &[Value], kind: &str, after: &[Value]) -> Vec<Value> {
    let mut nodes = vec![frame(json!({"fill":"#e8edf6"})), field("frame")];
    nodes.extend_from_slice(mask);
    nodes[2]["isMask"] = json!(kind);
    nodes.extend(list("frame"));
    nodes.extend_from_slice(after);
    nodes
}

#[test]
fn later_siblings_are_seen_through_a_mask() {
    let content = |zoom: f64| alone(&list("frame"), zoom);
    for (name, mask) in masks() {
        for zoom in [1.0, 1.5] {
            let ground = [frame(json!({"fill":"#e8edf6"})), field("frame")];
            let ground = cpu(&at(&ground, zoom, false), size(zoom));
            let (content, by) = (content(zoom), alone(&mask, zoom));
            let expected = put(&content, Some((&by, alpha)), &ground);
            for direct in [false, true] {
                let name = format!("is-mask-{name}-{zoom}-{direct}");
                let nodes = siblings(&mask, "alpha", &[]);
                let drawn = both(&name, &at(&nodes, zoom, direct), size(zoom), PARITY);
                near(&name, &drawn, &expected, most(direct), 0);
                // It does something, and leaves something.
                let without = put(&content, None, &ground);
                let changed = (0..without.len()).filter(|&i| without[i] != expected[i]);
                assert!(changed.count() > 1000);
            }
        }
    }
}

/// Colors made alpha are as exact as alpha; a picture has the masks with several parts, 2 pixels for
/// one px, and is off along their edges.
#[test]
fn the_luminance_of_a_mask_is_that_of_css() {
    for (name, mask) in masks() {
        for zoom in [1.0, 2.0] {
            let ground = [frame(json!({"fill":"#e8edf6"})), field("frame")];
            let ground = cpu(&at(&ground, zoom, false), size(zoom));
            let (content, by) = (alone(&list("frame"), zoom), alone(&mask, zoom));
            let expected = put(&content, Some((&by, luminance)), &ground);
            let nodes = siblings(&mask, "luminance", &[]);
            let of_colors =
                ["round", "color", "gradient", "larger", "faint", "soft"].contains(&name);
            let alpha = siblings(&mask, "alpha", &[]);
            let alpha = cpu(&at(&alpha, zoom, false), size(zoom));
            for direct in [false, true] {
                let name = format!("luminance-{name}-{zoom}-{direct}");
                let drawn = both(&name, &at(&nodes, zoom, direct), size(zoom), PARITY);
                let few = match of_colors {
                    true => 0,
                    false => drawn.rgba.len() / 4 / if zoom == 2.0 { 100 } else { 25 },
                };
                near(&name, &drawn, &expected, most(direct), few);
                if !["round", "faint"].contains(&name.split('-').nth(1).unwrap()) {
                    assert!(alpha.apart(&drawn).beyond > 500, "{name}: not by alpha");
                }
            }
        }
    }
}

#[test]
fn masks_and_what_they_are_for_may_be_made_pictures() {
    let ground = [frame(json!({"fill":"#e8edf6"})), field("frame")];
    let content = made_content("frame");
    let round = json!({"fill":"#fff","radius":35});
    let round = vec![node(
        "mask",
        Some("frame"),
        "rectangle",
        [30.0, 20.0, 90.0, 70.0],
        round,
    )];
    let mut all = made_masks();
    all.push(("round", round));
    for (name, mask) in all {
        for (kind, factor) in [
            ("alpha", alpha as Factor),
            ("luminance", luminance as Factor),
        ] {
            for zoom in [1.0, 2.0] {
                let under = cpu(&at(&ground, zoom, false), size(zoom));
                let (over, by) = (alone(&content, zoom), alone(&mask, zoom));
                let expected = put(&over, Some((&by, factor)), &under);
                let mut nodes = ground.to_vec();
                nodes.extend_from_slice(&mask);
                nodes[2]["isMask"] = json!(kind);
                nodes.extend_from_slice(&content);
                for direct in [false, true] {
                    let name = format!("made-{kind}-{name}-{zoom}-{direct}");
                    let drawn = both(&name, &at(&nodes, zoom, direct), size(zoom), PARITY);
                    // The luminance is a picture of a picture, 2 pixels for one px.
                    let few = match kind {
                        "alpha" => 0,
                        _ => drawn.rgba.len() / 4 / if zoom == 2.0 { 100 } else { 25 },
                    };
                    near(&name, &drawn, &expected, most(direct), few);
                }
            }
        }
    }
}

/// White is as bright as it is opaque: text and icons then need no picture and stay sharp.
#[test]
fn a_white_mask_is_the_same_either_way() {
    let icon = json!({"viewBox":[0,0,24,24],"stroke":{"color":"#ffffff80","width":3},
        "fill":"#fff","parts":[{"d":"M12 1l3 8h8l-6 5 2 9-7-5-7 5 2-9-6-5h8z"}]});
    let mut letters = text("mask", "frame", [24.0, 34.0], "MASK", 44.0);
    letters["fill"] = json!("#ffffff");
    let icon = node(
        "mask",
        Some("frame"),
        "vector",
        [40.0, 15.0, 80.0, 80.0],
        json!({"vector":icon}),
    );
    for mask in [letters, icon] {
        let draw = |kind: &str| {
            cpu(
                &at(
                    &siblings(std::slice::from_ref(&mask), kind, &[]),
                    3.0,
                    false,
                ),
                size(3.0),
            )
        };
        assert_eq!(draw("alpha").rgba, draw("luminance").rgba);
    }
}

fn mask(id: &str, parent: &str, bounds: [f64; 4], look: Value) -> Value {
    let mut look = look;
    if look.get("isMask").is_none() {
        look["isMask"] = json!("alpha");
    }
    node(id, Some(parent), "rectangle", bounds, look)
}

fn plain(mut node: Value) -> Value {
    node.as_object_mut().unwrap().remove("isMask");
    node
}

/// A mode in the run meets the run alone, one on a masked node is put there after its mask, and a bar
/// sees the run and nothing below the mask.
#[test]
fn what_is_masked_is_a_group() {
    let by = mask(
        "mask",
        "frame",
        [20.0, 10.0, 120.0, 90.0],
        json!({"fill":"#ffffffd0","radius":30}),
    );
    let bar = json!({"fill":"#ffffff40","effects":[{"type":"backdrop-blur","radius":5}]});
    let bar = node("bar", Some("frame"), "frame", [0.0, 50.0, 160.0, 40.0], bar);
    let ink = json!({"fill":"#f0a030d9","radius":9,"blendMode":"multiply"});
    let ink = node(
        "ink",
        Some("frame"),
        "rectangle",
        [10.0, 20.0, 90.0, 60.0],
        ink,
    );
    let ground = [frame(json!({"fill":"#e8edf6"})), field("frame")];
    for (last, node) in [("bar", bar), ("ink", ink)] {
        let mut run = list("frame");
        run.push(node);
        for (zoom, clip) in [(1.0, false), (1.5, true)] {
            let below = cpu(&at(&ground, zoom, false), size(zoom));
            let (content, by_alone) = (alone(&run, zoom), alone(&[plain(by.clone())], zoom));
            let expected = put(&content, Some((&by_alone, alpha)), &below);
            for direct in [false, true] {
                let mut nodes = ground.to_vec();
                nodes[0]["clip"] = json!(clip);
                nodes.push(by.clone());
                nodes.extend(run.clone());
                let name = format!("masked-{last}-{zoom}-{direct}");
                let drawn = both(&name, &at(&nodes, zoom, direct), size(zoom), PARITY);
                // The picture that the bar shows is as large as what the mask leaves of it.
                let more = if last == "bar" { 2.0 } else { 1.0 };
                near(&name, &drawn, &expected, most(direct) + more, 0);
                nodes.remove(2);
                let without = cpu(&at(&nodes, zoom, direct), size(zoom));
                assert!(without.apart(&drawn).beyond > 2000, "{name}");
            }
        }
    }
    // What blends in a node with a mask, and a bar in it, meet that node alone.
    let fade = json!({"type":"linear","angle":90,"stops":[[0,"#000"],[1,"#0002"]]});
    let inside = |look: Value| {
        let ink = json!({"fill":"#38c5b0","blendMode":"multiply"});
        let mut nodes = vec![node(
            "layer",
            Some("frame"),
            "frame",
            [10.0, 10.0, 130.0, 90.0],
            look,
        )];
        let place = [30.0, 5.0, 70.0, 80.0];
        nodes.extend(list("layer"));
        nodes.push(node("ink", Some("layer"), "rectangle", place, ink));
        let bar = json!({"fill":"#ffffff40","effects":[{"type":"backdrop-blur","radius":5}]});
        nodes.push(node(
            "bar",
            Some("layer"),
            "frame",
            [10.0, 60.0, 130.0, 25.0],
            bar,
        ));
        nodes
    };
    let below = cpu(&at(&ground, 1.0, false), SIZE);
    let content = alone(&inside(json!({"clip":true})), 1.0);
    let paint = node(
        "paint",
        Some("frame"),
        "rectangle",
        [10.0, 10.0, 130.0, 90.0],
        json!({"fill":fade}),
    );
    let expected = put(&content, Some((&alone(&[paint], 1.0), alpha)), &below);
    for direct in [false, true] {
        let mut nodes = ground.to_vec();
        nodes.extend(inside(json!({"clip":true,"mask":fade})));
        let name = format!("masked-inside-{direct}");
        let drawn = both(&name, &at(&nodes, 1.0, direct), SIZE, PARITY);
        near(&name, &drawn, &expected, most(direct) + 2.0, 0);
    }
    // The other way round: the masked node blends as a whole.
    let look = |mode: &str| {
        json!({"fill":"#f0a030","radius":9,"blendMode":mode,"clip":true,
            "mask":{"type":"linear","angle":90,"stops":[[0,"#000"],[1,"#0000"]]}})
    };
    let place = [14.0, 14.0, 130.0, 90.0];
    let below = cpu(&at(&ground, 1.0, false), SIZE);
    let mut only = vec![node(
        "masked",
        Some("frame"),
        "frame",
        place,
        look("normal"),
    )];
    only.extend(list("masked"));
    let only_alone = alone(&only, 1.0);
    for direct in [false, true] {
        let mut nodes = ground.to_vec();
        nodes.extend(only.clone());
        nodes[2] = node("masked", Some("frame"), "frame", place, look("difference"));
        let name = format!("masked-difference-{direct}");
        let drawn = both(&name, &at(&nodes, 1.0, direct), SIZE, PARITY);
        let pixels = |all: &Pixels| all.rgba.as_chunks::<4>().0.to_vec();
        let pairs = pixels(&below).into_iter().zip(pixels(&only_alone));
        let expected = pairs.map(|(b, s)| bytes(blend("difference", straight(b), straight(s))));
        near(&name, &drawn, &expected.collect::<Vec<_>>(), 4.0, 0);
    }
}

/// A picture of a blur is made of more than what a mask leaves to be seen: of a layer whose children are
/// larger than it, and of a mask much larger than what it masks.
#[test]
fn blurs_take_in_what_a_mask_hides() {
    let soft = |radius: f64| json!([{"type":"blur","radius":radius}]);
    let ground = [frame(json!({"fill":"#e8edf6"})), field("frame")];
    let below = cpu(&at(&ground, 1.0, false), SIZE);
    let place = [50.0, 30.0, 60.0, 50.0];
    let layer = |look: Value| {
        // One lies beside the box, and only what is blurred of it reaches in.
        let part = |id: &str, bounds: [f64; 4]| {
            let look = json!({"fill":"#d02060"});
            node(id, Some("layer"), "rectangle", bounds, look)
        };
        vec![
            node("layer", Some("frame"), "frame", place, look),
            part("over", [70.0, 10.0, 12.0, 40.0]),
            part("beside", [112.0, 20.0, 30.0, 80.0]),
        ]
    };
    let blurred = json!({"effects":soft(6.0)});
    let mut masked = blurred.clone();
    masked["mask"] = json!("#000000b0");
    let paint = node(
        "p",
        Some("frame"),
        "rectangle",
        place,
        json!({"fill":"#000000b0"}),
    );

    let by = node(
        "mask",
        Some("frame"),
        "rectangle",
        [10.0, 10.0, 140.0, 100.0],
        json!({"fill":"#000","radius":30,"effects":soft(8.0),"isMask":"alpha"}),
    );
    let small = node(
        "small",
        Some("frame"),
        "rectangle",
        [30.0, 0.0, 30.0, 50.0],
        json!({"fill":"#2f49d1"}),
    );
    for (name, content, mask, all) in [
        ("layer", layer(blurred), paint, layer(masked)),
        (
            "mask",
            vec![small.clone()],
            plain(by.clone()),
            vec![by, small],
        ),
    ] {
        let (content, mask) = (alone(&content, 1.0), alone(&[mask], 1.0));
        let expected = put(&content, Some((&mask, alpha)), &below);
        for direct in [false, true] {
            let mut nodes = ground.to_vec();
            nodes.extend(all.clone());
            let name = format!("blurred-{name}-{direct}");
            let drawn = both(&name, &at(&nodes, 1.0, direct), SIZE, PARITY);
            // The pictures begin elsewhere, and so do their pixels.
            near(&name, &drawn, &expected, most(direct) + 2.0, 0);
        }
    }
}

/// Up to the next mask, not through a hidden one, in and through others, and out of sight without
/// anything to mask.
#[test]
fn a_mask_is_for_the_siblings_after_it() {
    let left = mask(
        "left",
        "frame",
        [10.0, 10.0, 60.0, 90.0],
        json!({"fill":"#000"}),
    );
    let right = mask(
        "right",
        "frame",
        [80.0, 20.0, 70.0, 90.0],
        json!({"fill":"#0008","radius":20}),
    );
    let red = node(
        "red",
        Some("frame"),
        "rectangle",
        ALL,
        json!({"fill":"#e03a5a"}),
    );
    let blue = node(
        "blue",
        Some("frame"),
        "rectangle",
        ALL,
        json!({"fill":"#2f49d1"}),
    );
    let base = frame(json!({"fill":"#ffffff"}));
    let draw = |name: &str, nodes: Vec<Value>| {
        let direct = cpu(&at(&nodes, 1.0, true), SIZE);
        let drawn = both(
            &format!("range-{name}"),
            &at(&nodes, 1.0, false),
            SIZE,
            PARITY,
        );
        assert!(drawn.apart(&direct).most <= 2, "{name}");
        drawn
    };
    let (white, red_, blue_half) = ([255; 4], [224, 58, 90, 255], [144, 158, 230, 255]);
    let two = draw(
        "two",
        vec![
            base.clone(),
            left.clone(),
            red.clone(),
            right.clone(),
            blue.clone(),
        ],
    );
    assert_eq!(
        [two.at(40, 50), two.at(5, 50), two.at(75, 50)],
        [red_, white, white]
    );
    assert!(
        two.at(110, 60)
            .iter()
            .zip(blue_half)
            .all(|(a, b)| a.abs_diff(b) <= 2),
        "{:?}",
        two.at(110, 60)
    );

    // As if it were not there, for its own siblings and for those of the mask before it.
    let mut hidden = right.clone();
    hidden["hidden"] = json!(true);
    hidden["bounds"] = json!({"x":0,"y":0,"width":0,"height":0});
    let one = draw(
        "hidden",
        vec![
            base.clone(),
            left.clone(),
            red.clone(),
            hidden.clone(),
            blue.clone(),
        ],
    );
    let expected = draw(
        "hidden-none",
        vec![base.clone(), left.clone(), red.clone(), blue.clone()],
    );
    assert_eq!(one.rgba, expected.rgba);
    let first = draw("hidden-first", vec![base.clone(), hidden, red.clone()]);
    assert_eq!(first.at(5, 5), red_);

    // One that lets nothing through, and two that have nothing to mask.
    let mut faint = left.clone();
    faint["opacity"] = json!(0);
    for (name, nodes) in [
        ("faint", vec![base.clone(), faint, red.clone()]),
        ("last", vec![base.clone(), left.clone()]),
        ("only", vec![base.clone(), left.clone(), right.clone()]),
    ] {
        let nothing = draw(name, nodes);
        assert!(nothing.rgba.iter().all(|v| *v == 255), "{name}");
    }

    // The circle is masked itself, by a fade of its own and by what is before it in the group.
    let group = node("group", Some("frame"), "frame", ALL, json!({}));
    let fade = json!({"type":"linear","angle":90,"stops":[[0,"#000"],[1,"#0000"]]});
    let circle = mask(
        "circle",
        "group",
        [30.0, 10.0, 100.0, 100.0],
        json!({"fill":"#fff","radius":50,"mask":fade}),
    );
    let mut inside = red.clone();
    inside["parentId"] = json!("group");
    let nested = draw("nested", vec![base, left, group, circle, inside]);
    // In the circle and in the box, where the fade has let three quarters of the red through.
    let there = nested.at(55, 60).map(f64::from);
    let through = 1.0 - (55.5 - 30.0) / 100.0;
    let expected = red_.map(|v| 255.0 + (f64::from(v) - 255.0) * through);
    assert!(
        there
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() <= 2.0),
        "{there:?} {expected:?}"
    );
    assert_eq!(
        [nested.at(80, 60), nested.at(33, 20), nested.at(12, 60)],
        [white; 3]
    );
}

/// Without its image a mask is the box of its placeholder: what it masks stays to be seen.
#[test]
fn a_mask_without_its_image_hides_nothing_in_its_box() {
    let red = json!({"fill":"#e03a5a"});
    let place = [20.0, 20.0, 100.0, 60.0];
    let mut by_image = node(
        "mask",
        Some("frame"),
        "image",
        place,
        json!({"assetId":"none","isMask":"alpha"}),
    );
    for kind in ["alpha", "luminance"] {
        by_image["isMask"] = json!(kind);
        let nodes = [
            frame(json!({})),
            by_image.clone(),
            node("red", Some("frame"), "rectangle", ALL, red.clone()),
        ];
        let drawn = cpu(&at(&nodes, 1.0, false), SIZE);
        let least = if kind == "alpha" { 255 } else { 230 };
        assert!(
            drawn.at(70, 70)[3] >= least,
            "{kind}: {:?}",
            drawn.at(70, 70)
        );
        assert_eq!(drawn.at(10, 10)[3], 0);
    }
    let mut look = red;
    look["mask"] = json!({"type":"image","assetId":"none","opacity":0.5});
    let nodes = [
        frame(json!({})),
        node("red", Some("frame"), "rectangle", place, look),
    ];
    let half = cpu(&at(&nodes, 1.0, false), SIZE).at(50, 50);
    assert!(half[3].abs_diff(128) <= 1, "{half:?}");
}

/// A sheet with everything: masks of either kind, in and over one another, and with blends and blurs.
fn sheet() -> Vec<Value> {
    let mut nodes = vec![frame(json!({"fill":"#e8edf6","clip":true})), field("frame")];
    let fade = json!({"type":"linear","angle":180,
        "stops":[[0,"#0000"],[0.2,"#000"],[0.8,"#000"],[1,"#0000"]]});
    let look = json!({"clip":true,"radius":14,"mask":fade,"fill":"#ffffffa0"});
    nodes.push(node(
        "scroll",
        Some("frame"),
        "frame",
        [6.0, 6.0, 70.0, 108.0],
        look,
    ));
    nodes.extend(list("scroll"));
    let look = json!({"clip":true,"radius":10,"blendMode":"multiply"});
    nodes.push(node(
        "panel",
        Some("frame"),
        "frame",
        [84.0, 6.0, 70.0, 108.0],
        look,
    ));
    let (_, group) = masks().pop().unwrap();
    let mut group: Vec<Value> = group;
    group[0]["parentId"] = json!("panel");
    group[0]["isMask"] = json!("luminance");
    group[0]["bounds"] = json!({"x":86,"y":10,"width":66,"height":50});
    group[1]["bounds"] = json!({"x":80,"y":30,"width":50,"height":40});
    nodes.extend(group);
    let photo = json!({"assetId":SKY,"fit":"cover","effects":[{"type":"blur","radius":1.5}]});
    nodes.push(node(
        "photo",
        Some("panel"),
        "image",
        [84.0, 6.0, 70.0, 60.0],
        photo,
    ));
    let soft = json!({"fill":"#fff","radius":25,"effects":[{"type":"blur","radius":3}]});
    nodes.push(mask("soft", "panel", [92.0, 60.0, 54.0, 50.0], soft));
    nodes.extend(list("panel"));
    let bar = json!({"fill":"#ffffff50","effects":[{"type":"backdrop-blur","radius":4}]});
    nodes.push(node(
        "bar",
        Some("panel"),
        "frame",
        [84.0, 80.0, 70.0, 20.0],
        bar,
    ));
    nodes
}

/// What is out of sight is left out, and nothing in sight changes for it.
#[test]
fn masked_parts_of_a_view_are_the_view() {
    let zoom = 2.0;
    let nodes = sheet();
    let whole = cpu(&at(&nodes, zoom, false), size(zoom));
    let (wide, tall) = size(zoom);
    for direct in [false, true] {
        both(
            &format!("sheet-{direct}"),
            &at(&nodes, zoom, direct),
            (wide, tall),
            PARITY,
        );
        for top in (0..tall).step_by(24) {
            let mut part = at(&nodes, zoom, direct);
            part.camera = Affine::translate((0.0, -f64::from(top))) * part.camera;
            part.options.viewport = Some(Rect::new(0.0, 0.0, wide.into(), 24.0));
            part.options.elide_clips = direct;
            let drawn = cpu(&part, (wide, 24));
            let from = usize::from(top) * usize::from(wide) * 4;
            let expected = whole.rgba[from..from + drawn.rgba.len()].iter();
            let far = drawn.rgba.iter().zip(expected).map(|(a, b)| a.abs_diff(*b));
            // The filters of shadows start on another grid.
            assert!(
                far.clone().max() <= Some(4),
                "{direct}, {top}: {:?}",
                far.max()
            );
        }
    }
}
