//! Paints and effects that are made textures (Task 65, P10): noise, patterns, meshes; texture,
//! halftone, dither. Each as a scene on both backends, and what a picture of them has to be.
use crate::support::{both, cpu, node, Picture, Pixels, PARITY};
use fagent_paint_vello::vello_common::kurbo::Affine;
use fagent_paint_vello::{
    encode_nodes, pixmap_source, EncodeOptions, Image, Keep, PaintScene, Painter, Prepared,
    Resources, Shelf,
};
use serde_json::{json, Value};
use std::borrow::Cow;

type Photo = (u32, u32, Vec<u8>);

struct Shown {
    scene: PaintScene,
    options: EncodeOptions,
    camera: Affine,
}

fn shown(nodes: Vec<Value>, camera: Affine) -> Shown {
    Shown {
        scene: serde_json::from_value(json!({ "nodes": nodes })).unwrap(),
        options: EncodeOptions::default(),
        camera,
    }
}

/// Remembers what is put there, or hands out the images it has instead.
#[derive(Default)]
struct Puts {
    seen: Vec<Photo>,
    images: std::vec::IntoIter<Image>,
}

impl Shelf for Puts {
    fn id(&self) -> u64 {
        0
    }
    fn put(
        &mut self,
        rgba: Cow<'_, [u8]>,
        width: u32,
        height: u32,
    ) -> Result<(Image, Keep), String> {
        let image = match self.images.next() {
            Some(image) => image,
            None => pixmap_source(rgba.to_vec(), width, height)?,
        };
        self.seen.push((width, height, rgba.into_owned()));
        Ok((image, Keep::default()))
    }
}

impl Shown {
    fn make(&self, prepared: &Prepared, resources: &mut Resources, shelf: &mut Puts) {
        let nodes = &self.scene.nodes;
        let making = prepared.make(nodes, resources, shelf, None, &mut || true);
        assert!(!making.left && making.failed.is_none(), "{making:?}");
    }

    fn resources(&self) -> Resources {
        let mut resources = Resources::new();
        let font = include_bytes!("../../../../renderer/fonts/NotoSans.ttf");
        let hash = "bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d";
        let manifest = json!({"id":"font","family":"Noto Sans","hash":hash,"url":""});
        let manifest = serde_json::from_value(manifest).unwrap();
        resources.add_font(&manifest, font).unwrap();
        resources
    }
}

impl Picture for Shown {
    fn images(&self) -> Vec<Photo> {
        let mut shelf = Puts::default();
        let prepared = Prepared::new(&self.scene);
        self.make(&prepared, &mut self.resources(), &mut shelf);
        shelf.seen
    }

    fn draw<P: Painter>(&self, p: &mut P, images: Vec<Image>) {
        let mut resources = self.resources();
        let prepared = Prepared::new(&self.scene);
        let mut shelf = Puts {
            images: images.into_iter(),
            ..Puts::default()
        };
        self.make(&prepared, &mut resources, &mut shelf);
        let nodes = &self.scene.nodes;
        encode_nodes(
            p,
            nodes,
            &prepared,
            &mut resources,
            self.camera,
            self.options,
        );
    }
}

fn frame(width: f64, height: f64, look: Value) -> Value {
    node("frame", None, "frame", [0.0, 0.0, width, height], look)
}

fn boxed(id: &str, bounds: [f64; 4], look: Value) -> Value {
    node(id, Some("frame"), "rectangle", bounds, look)
}

/// A box with `paint` as its fill, as a scene has it.
fn filled(id: &str, bounds: [f64; 4], paint: Value) -> Value {
    boxed(id, bounds, json!({ "extraFills": [paint] }))
}

fn text(id: &str, bounds: [f64; 4], line: &str, size: f64, look: Value) -> Value {
    let mut n = node(
        id,
        Some("frame"),
        "text",
        bounds,
        json!({"fill":"#13182a","fontId":"font",
        "fontSize":size,"lineHeight":size * 1.3,
        "lines":[{"text":line,"x":0,"y":size,"width":bounds[2]}]}),
    );
    n.as_object_mut()
        .unwrap()
        .extend(look.as_object().unwrap().clone());
    n
}

/// The node `tile`, 24 × 24 with a dot, a letter of its own color and an edge, which is not drawn itself.
fn tile(at: [f64; 2]) -> Vec<Value> {
    let [x, y] = at;
    let part = |id: &str, bounds: [f64; 4], look: Value| {
        let mut n = boxed(id, bounds, look);
        n["parentId"] = json!("tile");
        n
    };
    vec![
        boxed(
            "tile",
            [x, y, 24.0, 24.0],
            json!({"fill":"#e0e7ff","opacity":0}),
        ),
        part(
            "dot",
            [x + 4.0, y + 4.0, 10.0, 10.0],
            json!({"fill":"#4338ca","radius":5}),
        ),
        part("line", [x + 16.0, y, 2.0, 24.0], json!({"fill":"#f59e0b"})),
        // Out of the tile, which ends there.
        part(
            "out",
            [x + 20.0, y + 18.0, 12.0, 12.0],
            json!({"fill":"#dc2626"}),
        ),
    ]
}

/// Every kind in several settings, 4 columns of 100 × 80.
fn sheet() -> Vec<Value> {
    let mut nodes = vec![frame(456.0, 632.0, json!({"fill":"#ffffff","clip":true}))];
    nodes.extend(tile([500.0, 0.0]));
    let photo = json!({"type":"linear","angle":120,
        "stops":[[0,"#fde68a"],[0.5,"#ef4444"],[1,"#1e1b4b"]]});
    let mesh = json!({"type":"mesh","points":[[0,0,"#f97316"],[1,0.1,"#ec4899"],
        [0.9,1,"#6366f1"],[0.1,0.9,"#22d3ee"],[0.5,0.5,"#fef9c3"]]});
    let looks = [
        json!({"fill":"#fde68a","extraFills":[{"type":"noise","size":1,"density":0.4,"colors":["#00000066"]}]}),
        json!({"fill":"#1e293b","extraFills":[{"type":"noise","size":2,"density":0.3,"colors":["#ffffff80","#38bdf880"],"seed":7}]}),
        json!({"fill":"#f97316","extraFills":[{"type":"noise","size":3,"colors":["#ffffff"],"blendMode":"overlay"},
            {"type":"pattern","nodeId":"tile","gap":8,"opacity":0.4}]}),
        json!({"extraFills":[{"type":"noise","size":6,"density":0.5,"colors":["#ef4444","#22c55e","#3b82f6"]}]}),
        json!({"radius":20,"fill":"#f1f5f9","extraFills":[{"type":"noise","size":30,"density":0.5,"colors":["#0ea5e9"]}]}),
        json!({"extraFills":[{"type":"pattern","nodeId":"tile"}]}),
        json!({"extraFills":[{"type":"pattern","nodeId":"tile","offset":"row","gap":4}]}),
        json!({"radius":40,"extraFills":[{"type":"pattern","nodeId":"tile","offset":"column","scale":0.5}]}),
        json!({"fill":"#fff7ed","extraFills":[{"type":"pattern","nodeId":"tile","scale":1.7,"gap":9}]}),
        json!({"extraFills":[mesh.clone()]}),
        json!({"radius":40,"extraFills":[{"type":"mesh","points":[[0,0,"#0000"],[1,0,"#2563eb"],[0.5,1,"#db2777"]]}]}),
        json!({"fill":"#ffffff","stroke":{"color":["#888","#888","#888","#888"],"width":[8,8,8,8],"align":"inside","paint":mesh}}),
        json!({"fill":"#ffffff","radius":16,"stroke":{"color":["#888","#888","#888","#888"],"width":[12,12,12,12],"align":"inside","paint":{"type":"pattern","nodeId":"tile","scale":0.5}}}),
        json!({"fill":"#334155","radius":12,"effects":[{"type":"texture","size":2,"radius":4}]}),
        json!({"fill":"#334155","radius":12,"effects":[{"type":"texture","size":10,"radius":12}]}),
        json!({"fill":"#b45309","radius":40,"effects":[{"type":"texture","size":0.5,"radius":2},{"type":"blur","radius":1}]}),
        json!({"extraFills":[{"type":"pattern","nodeId":"tile"}],"effects":[{"type":"texture","size":20,"radius":20}]}),
        json!({"extraFills":[photo.clone()],"effects":[{"type":"halftone","size":4}]}),
        json!({"extraFills":[photo.clone()],"effects":[{"type":"halftone","size":8,"colors":["#111827","#fef3c7"]}]}),
        json!({"extraFills":[photo.clone()],"radius":40,"effects":[{"type":"halftone","size":2,"colors":["#1d4ed8"]}]}),
        json!({"extraFills":[photo.clone()],"effects":[{"type":"blur","radius":8},{"type":"halftone","size":6,"colors":["#000"]}]}),
        json!({"extraFills":[photo.clone()],"effects":[{"type":"dither","size":2}]}),
        json!({"extraFills":[photo.clone()],"effects":[{"type":"dither","size":2,"colors":["#000000","#ffffff"]}]}),
        json!({"extraFills":[photo],"radius":24,"effects":[{"type":"dither","size":4,"colors":["#1e1b4b","#db2777","#fde68a","#ffffff"]}]}),
    ];
    for (i, look) in looks.into_iter().enumerate() {
        let (x, y) = ((i % 4) as f64 * 110.0 + 13.0, (i / 4) as f64 * 88.0 + 10.0);
        nodes.push(boxed(&format!("box{i}"), [x, y, 100.0, 80.0], look));
    }
    let words = [
        json!({"fill":{"type":"noise","size":1,"density":0.7,"colors":["#111827"]}}),
        json!({"fill":{"type":"pattern","nodeId":"tile","scale":0.4}}),
        json!({"fill":{"type":"mesh","points":[[0,0,"#f97316"],[1,0,"#ec4899"],[0.5,1,"#6366f1"]]}}),
        json!({"effects":[{"type":"texture","size":1.5,"radius":3}]}),
    ];
    for (i, look) in words.into_iter().enumerate() {
        let x = i as f64 * 110.0 + 13.0;
        nodes.push(text(
            &format!("words{i}"),
            [x, 540.0, 100.0, 60.0],
            "Ragü",
            40.0,
            look,
        ));
    }
    nodes
}

#[test]
fn every_kind_on_both_backends() {
    for (scale, width, height) in [(1.0, 456, 632), (3.0, 1368, 1896)] {
        let picture = shown(sheet(), Affine::scale(scale));
        both(
            &format!("textures-{scale}"),
            &picture,
            (width, height),
            PARITY,
        );
    }
}

fn near(a: [u8; 4], b: [u8; 4], most: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= most)
}

fn size((width, height): (f64, f64), scale: f64) -> (u16, u16) {
    ((width * scale) as u16, (height * scale) as u16)
}

/// Everything within `bounds`, but for the pixels along its edges.
fn within(shown: &Pixels, bounds: [f64; 4], scale: f64) -> Vec<[u8; 4]> {
    let [x, y, width, height] = bounds;
    let steps = |from: f64, to: f64| (from * scale).ceil() as u32 + 1..(to * scale) as u32 - 1;
    let rows = steps(y, y + height).flat_map(|y| steps(x, x + width).map(move |x| (x, y)));
    rows.map(|(x, y)| shown.at(x, y)).collect()
}

/// Of one color, whatever the size of a tile, the way it is moved and the scale: no line shows where
/// two meet.
#[test]
fn tiles_have_no_seams() {
    const COLOR: [u8; 4] = [40, 90, 160, 255];
    let bounds = [10.3, 7.0, 180.0, 130.0];
    let mut paints = vec![
        json!({"type":"noise","size":0.7,"density":1,"colors":["#285aa0"]}),
        json!({"type":"noise","size":11.3,"density":1,"colors":["#285aa0"]}),
    ];
    for offset in [Value::Null, json!("row"), json!("column")] {
        for scale in [1.0, 0.37, 2.21] {
            let mut paint = json!({"type":"pattern","nodeId":"plain","scale":scale});
            if !offset.is_null() {
                paint["offset"] = offset.clone();
            }
            paints.push(paint);
        }
    }
    for (i, paint) in paints.iter().enumerate() {
        for scale in [1.0, 0.31, 1.37, 3.3] {
            let nodes = vec![
                frame(200.0, 150.0, json!({})),
                boxed(
                    "plain",
                    [40.0, 90.0, 13.7, 9.1],
                    json!({"fill":"#285aa0","opacity":0}),
                ),
                filled("a", bounds, paint.clone()),
            ];
            let picture = shown(nodes, Affine::scale(scale));
            let name = format!("seams-{i}-{scale}");
            let shown = both(&name, &picture, size((200.0, 150.0), scale), PARITY);
            let off = within(&shown, bounds, scale)
                .into_iter()
                .find(|at| !near(*at, COLOR, 1));
            assert_eq!(off, None, "{paint} at {scale}");
        }
    }
}

/// A pattern is the node drawn as often as it takes: at every tile, moved and gone with its gap.
#[test]
fn a_pattern_is_the_node_repeated() {
    let part = |id: &str, bounds: [f64; 4], look: Value| boxed(id, bounds, look);
    let look = |k: usize| match k {
        0 => json!({"fill":"#e0e7ff"}),
        1 => json!({"fill":"#4338ca","radius":5}),
        _ => json!({"fill":"#f59e0b"}),
    };
    let parts = [
        [0.0, 0.0, 24.0, 16.0],
        [4.0, 3.0, 10.0, 10.0],
        [18.0, 0.0, 2.0, 16.0],
    ];
    let area = [10.0, 10.0, 200.0, 120.0];
    for (offset, gap) in [(None, 0.0), (Some("row"), 4.0), (Some("column"), 8.0)] {
        let mut tile = vec![part("tile", [300.0, 0.0, 24.0, 16.0], look(0))];
        for (k, [x, y, w, h]) in parts.into_iter().enumerate().skip(1) {
            let mut inner = part(&format!("p{k}"), [300.0 + x, y, w, h], look(k));
            inner["parentId"] = json!("tile");
            tile.push(inner);
        }
        let mut paint = json!({"type":"pattern","nodeId":"tile","gap":gap});
        if let Some(offset) = offset {
            paint["offset"] = json!(offset);
        }
        let mut nodes = vec![frame(220.0, 140.0, json!({}))];
        nodes.append(&mut tile);
        nodes.push(filled("a", area, paint.clone()));

        let holder = json!({"clip":true});
        let mut repeated = vec![frame(220.0, 140.0, json!({})), {
            let mut holder = boxed("holder", area, holder);
            holder["kind"] = json!("frame");
            holder
        }];
        let (width, height) = (24.0 + gap, 16.0 + gap);
        for (column, row) in (-1..12).flat_map(|c| (-1..10).map(move |r| (c, r))) {
            let half = |other: i32| 0.5 * f64::from(other.rem_euclid(2));
            let right = if offset == Some("row") {
                half(row)
            } else {
                0.0
            };
            let down = if offset == Some("column") {
                half(column)
            } else {
                0.0
            };
            for (k, [x, y, w, h]) in parts.into_iter().enumerate() {
                let x = area[0] + (f64::from(column) + right) * width + x;
                let y = area[1] + (f64::from(row) + down) * height + y;
                let mut copy = part(&format!("{column}/{row}/{k}"), [x, y, w, h], look(k));
                copy["parentId"] = json!("holder");
                repeated.push(copy);
            }
        }
        for scale in [1.0, 2.0] {
            let to = size((220.0, 140.0), scale);
            let pattern = both(
                &format!("pattern-{gap}-{scale}"),
                &shown(nodes.clone(), Affine::scale(scale)),
                to,
                PARITY,
            );
            let expected = cpu(&shown(repeated.clone(), Affine::scale(scale)), to);
            let apart = pattern.apart(&expected);
            // At 1 the edge of a circle comes from four pixels, not from its exact cover.
            let most = if scale == 1.0 { 40.0 } else { 1.0 };
            assert!(
                apart.share < most && apart.most < 40,
                "{paint} at {scale}: {apart:?}"
            );
        }
    }
}

/// Where its node is, how it is turned there and whether it is seen are nothing to a pattern.
#[test]
fn a_pattern_is_the_same_wherever_its_node_is() {
    let tile = [300.0, 40.0, 100.0, 20.0];
    let child = |bounds: [f64; 4], look: Value| {
        let mut child = boxed(
            "child",
            [300.0 + bounds[0], 40.0, bounds[2], bounds[3]],
            look,
        );
        child["parentId"] = json!("tile");
        child
    };
    let half = [40.0, 0.0, 60.0, 20.0];
    let fade = json!({"type":"linear","angle":90,"stops":[[0,"#000000"],[1,"#00000033"]]});
    let over = json!({"type":"linear","angle":0,"stops":[[0,"#0088ff"],[1,"#ff008880"]],
        "blendMode":"multiply"});
    let bar = json!({"fill":"#ffffff40","effects":[{"type":"backdrop-blur","radius":3}]});
    let looks = [
        ("mask", json!({"mask":fade}), json!({"fill":"#0088ff"})),
        (
            "mode",
            json!({"blendMode":"multiply"}),
            json!({"fill":"#0088ff","radius":8}),
        ),
        (
            "child",
            json!({}),
            json!({"fill":"#0088ff","blendMode":"multiply"}),
        ),
        (
            "clip",
            json!({"clip":true,"radius":6}),
            json!({"fill":"#0088ff","blendMode":"difference"}),
        ),
        (
            "turned",
            json!({}),
            json!({"fill":"#0088ff","blendMode":"multiply","rotate":20}),
        ),
        (
            "fills",
            json!({"extraFills":[over]}),
            json!({"fill":"#0088ff80"}),
        ),
        (
            "shadow",
            json!({}),
            json!({"fill":"#0088ff80","shadow":[{"x":-6,"y":0,"blur":4,"spread":0,
            "color":"#0a0a0a80","inset":false,"blendMode":"multiply"}]}),
        ),
        ("bar", json!({"radius":5}), bar),
        (
            "masks",
            json!({}),
            json!({"fill":"#ffffff80","isMask":"alpha"}),
        ),
        (
            "blur",
            json!({"effects":[{"type":"blur","radius":3}]}),
            json!({"fill":"#0088ff"}),
        ),
    ];
    let copies = json!({"type":"linear","count":3,"offset":[30,0]});
    let places = [
        vec![
            json!({}),
            json!({"opacity":0}),
            json!({"rotate":90}),
            json!({"rotate":35,"flip":"x","opacity":0}),
        ],
        vec![
            json!({"repeat":copies}),
            json!({"repeat":copies,"rotate":90,"opacity":0}),
        ],
    ];
    let mut wrong = Vec::new();
    for (name, own, inner) in looks {
        let draw = |place: &Value| {
            let mut source = boxed("tile", tile, json!({"fill":"#ffcc00"}));
            source["kind"] = json!("frame");
            for look in [&own, place] {
                let look = look.as_object().unwrap().clone();
                source.as_object_mut().unwrap().extend(look);
            }
            let mut nodes = vec![frame(220.0, 140.0, json!({"fill":"#ffffff"})), source];
            nodes.push(child(half, inner.clone()));
            if name == "masks" {
                let mut seen = child([20.0, 0.0, 70.0, 20.0], json!({"fill":"#d94f8a"}));
                seen["id"] = json!("seen");
                nodes.push(seen);
            }
            let paint = json!({"type":"pattern","nodeId":"tile","gap":4});
            nodes.push(filled("a", [10.0, 10.0, 200.0, 120.0], paint));
            shown(nodes, Affine::IDENTITY)
        };
        for (first, place) in
            (places.iter()).flat_map(|p| p[1..].iter().map(|place| (&p[0], place)))
        {
            let expected = cpu(&draw(first), (220, 140));
            let found = both(&format!("tile-{name}"), &draw(place), (220, 140), PARITY);
            let apart = found.apart(&expected);
            if apart.most > 2 {
                wrong.push(format!("{name}, {place}: {apart:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A line that is seen by its stroke alone has no area to repeat.
#[test]
fn a_pattern_of_a_box_without_height_is_nothing() {
    let line = json!({"stroke":{"color":["#888","#888","#888","#888"],"width":[4,4,4,4],"align":"center"}});
    for gap in [0, 8] {
        let paint = json!({"type":"pattern","nodeId":"tile","gap":gap});
        let nodes = |fills: Value| {
            vec![
                frame(120.0, 80.0, json!({"fill":"#ffffff"})),
                boxed("tile", [300.0, 0.0, 100.0, 0.0], line.clone()),
                boxed(
                    "a",
                    [10.0, 10.0, 90.0, 60.0],
                    json!({"fill":"#111111","extraFills":fills}),
                ),
            ]
        };
        let found = both(
            "line",
            &shown(nodes(json!([paint])), Affine::IDENTITY),
            (120, 80),
            PARITY,
        );
        let plain = cpu(&shown(nodes(json!([])), Affine::IDENTITY), (120, 80));
        assert_eq!(found.apart(&plain).most, 0, "gap {gap}");
    }
}

/// In a blurred layer, and behind a bar that blurs what is behind it, a pattern is what the nodes it
/// repeats would be there.
#[test]
fn a_pattern_goes_into_the_pictures_of_others() {
    let stripe = |id: String, y: f64, parent: &str| {
        let mut stripe = boxed(&id, [20.0, y, 160.0, 12.0], json!({"fill":"#4338ca"}));
        stripe["parentId"] = json!(parent);
        stripe
    };
    let card = |look: Value| boxed("card", [20.0, 20.0, 160.0, 96.0], look);
    let bar = json!({"fill":"#ffffff40","effects":[{"type":"backdrop-blur","radius":5}]});
    let bar = boxed("bar", [0.0, 50.0, 200.0, 60.0], bar);
    for (name, effects, over) in [
        ("layer", json!([{"type":"blur","radius":4}]), vec![]),
        ("bar", json!([]), vec![bar]),
    ] {
        let tile = vec![
            boxed(
                "tile",
                [300.0, 0.0, 10.0, 24.0],
                json!({"fill":"#fef3c7","opacity":0}),
            ),
            {
                let mut half = boxed("half", [300.0, 0.0, 10.0, 12.0], json!({"fill":"#4338ca"}));
                half["parentId"] = json!("tile");
                half
            },
        ];
        let paint = json!({"type":"pattern","nodeId":"tile"});
        let mut nodes = vec![frame(200.0, 140.0, json!({"fill":"#ffffff","clip":true}))];
        nodes.extend(tile);
        nodes.push(card(json!({"extraFills":[paint],"effects":effects})));
        nodes.extend(over.clone());
        let mut plain = vec![frame(200.0, 140.0, json!({"fill":"#ffffff","clip":true}))];
        plain.push(card(json!({"fill":"#fef3c7","effects":effects})));
        plain.extend((0..4).map(|i| stripe(format!("s{i}"), 20.0 + 24.0 * f64::from(i), "card")));
        plain.extend(over);
        for scale in [1.0, 2.0] {
            let to = size((200.0, 140.0), scale);
            let camera = Affine::scale(scale);
            let found = both(
                &format!("within-{name}-{scale}"),
                &shown(nodes.clone(), camera),
                to,
                PARITY,
            );
            let apart = found.apart(&cpu(&shown(plain.clone(), camera), to));
            assert!(apart.most <= 8, "{name} at {scale}: {apart:?}");
        }
    }
}

/// Drawn smaller, a texture is the mean of what it is, and grains too small to be seen are one color.
#[test]
fn from_far_away_they_are_their_mean() {
    let gray = json!({"type":"linear","angle":90,"stops":[[0,"#808080"],[1,"#808080"]]});
    let ink = json!(["#000000", "#ffffff"]);
    let half = [148, 148, 148, 255];
    for (look, expected, most) in [
        (
            json!({"extraFills":[{"type":"noise","size":2,"colors":["#000000","#ffffff"],"density":1}]}),
            [128, 128, 128, 255],
            14,
        ),
        (
            json!({"fill":"#ffffff","extraFills":[{"type":"noise","size":2,"density":0.42}]}),
            half,
            14,
        ),
        (
            json!({"extraFills":[{"type":"pattern","nodeId":"tile"}]}),
            [128, 128, 128, 255],
            5,
        ),
        (
            json!({"extraFills":[gray],"effects":[{"type":"halftone","size":4,"colors":ink}]}),
            [128, 128, 128, 255],
            12,
        ),
        (
            json!({"extraFills":[gray],"effects":[{"type":"dither","size":2,"colors":ink}]}),
            [128, 128, 128, 255],
            8,
        ),
    ] {
        for scale in [0.24, 0.09] {
            let nodes = vec![
                frame(800.0, 800.0, json!({})),
                boxed(
                    "tile",
                    [900.0, 0.0, 4.0, 4.0],
                    json!({"fill":"#000000","opacity":0}),
                ),
                {
                    let mut half = boxed("half", [900.0, 0.0, 2.0, 4.0], json!({"fill":"#ffffff"}));
                    half["parentId"] = json!("tile");
                    half
                },
                boxed("a", [0.0, 0.0, 800.0, 800.0], look.clone()),
            ];
            let picture = shown(nodes, Affine::scale(scale));
            let shown = both("mean", &picture, size((800.0, 800.0), scale), PARITY);
            let all = within(&shown, [0.0, 0.0, 800.0, 800.0], scale);
            let sum = |k: usize| all.iter().map(|at| u32::from(at[k])).sum::<u32>();
            let mean = [0, 1, 2, 3].map(|k| (sum(k) / all.len() as u32) as u8);
            assert!(near(mean, expected, 6), "{look} at {scale}: {mean:?}");
            // Dots as large as the pixels they are seen in still make a pattern with those.
            let off = all
                .iter()
                .find(|at| scale < 0.2 && !near(**at, expected, most));
            assert_eq!(off, None, "{look} at {scale}, expected {expected:?}");
        }
    }
}

/// Seen in part, moved by a part of a pixel or not culled: what a texture moves out of its box is
/// never cut off.
#[test]
fn a_texture_reaches_as_far_as_it_is_drawn() {
    let look = json!({"fill":"#334155","effects":[{"type":"texture","size":14,"radius":40}]});
    let nodes = vec![
        frame(200.0, 200.0, json!({})),
        boxed("a", [60.0, 60.0, 80.0, 80.0], look),
    ];
    let whole = cpu(&shown(nodes.clone(), Affine::IDENTITY), (200, 200));
    let drawn = |x: u32, y: u32| whole.at(x, y)[3] > 0;
    let all = || (0..200).flat_map(|y| (0..200).map(move |x| (x, y)));
    let out = all()
        .filter(|&(x, y)| drawn(x, y) && !(60..140).contains(&x))
        .count();
    assert!(out > 300, "it does reach out: {out}");
    let mut tiles = vec![[0_u8; 4]; 200 * 200];
    for (left, top) in (0..5).flat_map(|c| (0..5).map(move |r| (c * 40, r * 40))) {
        let mut part = shown(
            nodes.clone(),
            Affine::translate((-f64::from(left), -f64::from(top))),
        );
        part.options.viewport = Some(fagent_paint_vello::vello_common::kurbo::Rect::new(
            0.0, 0.0, 40.0, 40.0,
        ));
        let part = cpu(&part, (40, 40));
        for (x, y) in (0..40).flat_map(|y| (0..40).map(move |x| (x, y))) {
            tiles[((top + y) * 200 + left + x) as usize] = part.at(x, y);
        }
    }
    let off = all().filter(|&(x, y)| !near(whole.at(x, y), tiles[(y * 200 + x) as usize], 1));
    assert_eq!(off.count(), 0);
}

/// Dithered last a layer has two colors, blurred last it has all between them.
#[test]
fn effects_are_applied_in_the_order_of_the_list() {
    let blur = json!({"type":"blur","radius":3});
    let dither = json!({"type":"dither","size":4,"colors":["#000000","#ffffff"]});
    let between = |effects: Value| {
        let ramp = json!({"type":"linear","angle":90,"stops":[[0,"#000000"],[1,"#ffffff"]]});
        let look = json!({"extraFills":[ramp],"effects":effects});
        let nodes = vec![
            frame(120.0, 80.0, json!({"clip":true})),
            boxed("a", [0.0, 0.0, 120.0, 80.0], look),
        ];
        let shown = cpu(&shown(nodes, Affine::scale(2.0)), (240, 160));
        let middle = within(&shown, [20.0, 20.0, 80.0, 40.0], 2.0);
        middle
            .iter()
            .filter(|at| (20..235).contains(&at[0]))
            .count()
            * 100
            / middle.len()
    };
    assert_eq!(between(json!([blur, dither])), 0);
    assert!(between(json!([dither, blur])) > 90);
}
