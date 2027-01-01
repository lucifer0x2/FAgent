//! `effects`: blurs of a layer and of what is behind one, through pictures made once on the CPU.
use crate::support::{both, cpu, node, Picture, Pixels, PARITY};
use fagent_paint_vello::vello_common::kurbo::{Affine, Rect};
use fagent_paint_vello::{
    encode_nodes, pixmap_source, small_copy, EncodeOptions, Image, Keep, PaintScene, Painter,
    Prepared, Resources, Shelf,
};
use serde_json::{json, Value};
use std::borrow::Cow;

const FONT: &[u8] = include_bytes!("../../../../renderer/fonts/NotoSans.ttf");
const HASH: &str = "bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d";

/// A phone screen in small: a gradient with cards, lines of text and an image on it.
const SIZE: (u16, u16) = (200, 240);
pub const SKY: &str = "sky";

/// Width, height and premultiplied RGBA8.
type Photo = (u32, u32, Vec<u8>);

fn picture_of_sky() -> Photo {
    let pixel = |i: u32| {
        let (x, y) = (i % 64, i / 64);
        match (x / 8 + y / 8) % 2 {
            0 => [250, 200 - 2 * y as u8, 40, 255],
            _ => [20, 90, 60 + 2 * x as u8, 255],
        }
    };
    (64, 48, (0..64 * 48).flat_map(pixel).collect())
}

/// Larger than the copy that pictures are drawn from: colored squares of 128 pixels.
const TILES: &str = "tiles";

fn picture_of_tiles() -> Photo {
    let pixel = |i: u32| match (i % 1024 / 128 + i / 1024 / 128) % 3 {
        0 => [250, 60, 40, 255],
        1 => [20, 90, 200, 255],
        _ => [255, 230, 120, 255],
    };
    (1024, 768, (0..1024 * 768).flat_map(pixel).collect())
}

/// Dots, much finer than the pictures of a wide blur: 12 × 12 with a dot of 4 × 4.
const DOTS: &str = "dots";

fn picture_of_dots() -> Photo {
    let pixel = |i: u32| match (i % 12 < 4) && (i / 12 < 4) {
        true => [10, 20, 60, 255],
        false => [240, 240, 250, 255],
    };
    (12, 12, (0..144).flat_map(pixel).collect())
}

/// Something with alpha: rings that fade, 40 × 40.
pub const HOLES: &str = "holes";

fn picture_of_holes() -> Photo {
    let pixel = |i: u32| {
        let (x, y) = (f64::from(i % 40) - 19.5, f64::from(i / 40) - 19.5);
        let alpha = 0.5 + 0.5 * (x.hypot(y) / 3.0).cos();
        [0.9, 0.4, 0.15, 1.0].map(|v| (v * alpha * 255.0).round() as u8)
    };
    (40, 40, (0..1600).flat_map(pixel).collect())
}

fn photos() -> [(&'static str, Photo); 4] {
    [
        (SKY, picture_of_sky()),
        (TILES, picture_of_tiles()),
        (DOTS, picture_of_dots()),
        (HOLES, picture_of_holes()),
    ]
}

pub fn text(id: &str, parent: &str, [x, y]: [f64; 2], line: &str, size: f64) -> Value {
    let look = json!({"fill":"#13182a","fontId":"font","fontSize":size,"lineHeight":size * 1.4,
        "lines":[{"text":line,"x":0,"y":size * 1.1,"width":size * 0.55 * line.len() as f64}]});
    let bounds = [x, y, size * 0.55 * line.len() as f64, size * 1.4];
    node(id, Some(parent), "text", bounds, look)
}

/// The screen without a bar.
fn screen(root: Value) -> Vec<Value> {
    let fade = json!({"type":"linear","angle":160,"stops":[[0,"#fff1c4"],[1,"#3d6bd9"]]});
    let mut frame = node(
        "frame",
        None,
        "frame",
        [0.0, 0.0, 200.0, 240.0],
        json!({"fill":fade}),
    );
    let extra = root.as_object().unwrap().clone();
    frame.as_object_mut().unwrap().extend(extra);
    let mut nodes = vec![frame];
    for (i, color) in ["#ff2d55", "#34c759", "#ffcc00", "#5856d6"]
        .iter()
        .enumerate()
    {
        let (card, y) = (format!("card{i}"), 8.0 + 58.0 * i as f64);
        let look = json!({"fill":"#ffffff","radius":10,"clip":true,
            "shadow":[{"y":2,"blur":8,"color":"#13182a40"}]});
        nodes.push(node(
            &card,
            Some("frame"),
            "frame",
            [8.0, y, 184.0, 50.0],
            look,
        ));
        let look = json!({"fill":color,"radius":8});
        let id = format!("dot{i}");
        nodes.push(node(
            &id,
            Some(&card),
            "rectangle",
            [16.0, y + 8.0, 34.0, 34.0],
            look,
        ));
        nodes.push(text(
            &format!("title{i}"),
            &card,
            [58.0, y + 6.0],
            "Swim lane 4",
            13.0,
        ));
        nodes.push(text(
            &format!("line{i}"),
            &card,
            [58.0, y + 26.0],
            "Opens at noon today",
            9.0,
        ));
    }
    let look = json!({"assetId":SKY,"fit":"cover","radius":6});
    nodes.push(node(
        "photo",
        Some("frame"),
        "image",
        [130.0, 150.0, 60.0, 50.0],
        look,
    ));
    nodes
}

fn with(mut nodes: Vec<Value>, more: impl IntoIterator<Item = Value>) -> Vec<Value> {
    nodes.extend(more);
    nodes
}

fn bar(id: &str, parent: &str, bounds: [f64; 4], radius: f64, look: Value) -> Value {
    let mut bar = json!({"fill":"#ffffff40","radius":radius});
    let look = look.as_object().unwrap().clone();
    bar.as_object_mut().unwrap().extend(look);
    node(id, Some(parent), "frame", bounds, bar)
}

fn backdrop(radius: f64) -> Value {
    json!({"effects":[{"type":"backdrop-blur","radius":radius}]})
}

fn blur(radius: f64) -> Value {
    json!({"effects":[{"type":"blur","radius":radius}]})
}

pub struct Shown {
    pub scene: PaintScene,
    pub options: EncodeOptions,
    pub camera: Affine,
}

pub fn shown(nodes: Vec<Value>, zoom: f64) -> Shown {
    Shown {
        scene: serde_json::from_value(json!({ "nodes": nodes })).unwrap(),
        options: EncodeOptions::default(),
        camera: Affine::scale(zoom),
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
    /// With the photos as `images` has them, if it does.
    fn resources(&self, images: &mut dyn Iterator<Item = Image>) -> Resources {
        let mut resources = Resources::new();
        let manifest = json!({"id":"font","family":"Noto Sans","hash":HASH,"url":""});
        let manifest = serde_json::from_value(manifest).unwrap();
        resources.add_font(&manifest, FONT).unwrap();
        for (id, (width, height, rgba)) in photos() {
            if let Some(image) = images.next() {
                resources.add_image(id, image);
            }
            resources.add_copy(id, small_copy(&rgba, width, height).unwrap());
        }
        resources
    }

    fn make(&self, prepared: &Prepared, resources: &mut Resources, shelf: &mut Puts) {
        let making = prepared.make(&self.scene.nodes, resources, shelf, None, &mut || true);
        assert!(!making.left && making.failed.is_none(), "{making:?}");
    }
}

impl Picture for Shown {
    fn images(&self) -> Vec<Photo> {
        let mut shelf = Puts::default();
        let prepared = Prepared::new(&self.scene);
        self.make(
            &prepared,
            &mut self.resources(&mut std::iter::empty()),
            &mut shelf,
        );
        let mut images: Vec<_> = photos().map(|(_, photo)| photo).into();
        images.append(&mut shelf.seen);
        images
    }

    fn draw<P: Painter>(&self, p: &mut P, images: Vec<Image>) {
        let mut images = images.into_iter();
        let mut resources = self.resources(&mut images);
        let prepared = Prepared::new(&self.scene);
        let mut shelf = Puts {
            images,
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

fn size(zoom: f64) -> (u16, u16) {
    let side = |side: u16| (f64::from(side) * zoom) as u16;
    (side(SIZE.0), side(SIZE.1))
}

/// `part` (px of the scene) of `pixels` blurred by definition, in premultiplied parts of 255; the
/// rest is empty. What is beyond the edges is mirrored there, or nothing.
pub fn gaussian(
    pixels: &Pixels,
    radius: f64,
    zoom: f64,
    mirrored: bool,
    part: [f64; 4],
) -> Blurred {
    let sigma = radius * zoom;
    let reach = (3.5 * sigma).ceil() as i64;
    let weight = |d: i64| (-(d as f64).powi(2) / (2.0 * sigma * sigma)).exp();
    let sum: f64 = (-reach..=reach).map(weight).sum();
    let weights: Vec<f64> = (-reach..=reach).map(|d| weight(d) / sum).collect();
    let (width, height) = (i64::from(pixels.width), i64::from(pixels.height));
    let [x0, y0, w, h] = part.map(|v| (v * zoom).round() as i64);
    let inside = |at: i64, side: i64| {
        let turn = at.rem_euclid(2 * side);
        let back = if turn < side {
            turn
        } else {
            2 * side - 1 - turn
        };
        ((0..side).contains(&at) || mirrored).then_some(back as usize)
    };
    let line = |at: i64, side: i64, from: &dyn Fn(usize) -> [f64; 4]| {
        let mut out = [0.0; 4];
        for (d, weight) in (at - reach..).zip(&weights) {
            if let Some(d) = inside(d, side) {
                let here = from(d);
                out = std::array::from_fn(|k| out[k] + here[k] * weight);
            }
        }
        out
    };
    let wide = width as usize;
    let mut rows = vec![[0.0; 4]; wide * height as usize];
    let mut all = rows.clone();
    for (y, row) in rows.chunks_mut(wide).enumerate() {
        for x in x0..x0 + w {
            let sharp = |x: usize| pixels.at(x as u32, y as u32).map(f64::from);
            row[x as usize] = line(x, width, &sharp);
        }
    }
    for (x, y) in (y0..y0 + h).flat_map(|y| (x0..x0 + w).map(move |x| (x, y))) {
        let at = |y: usize| rows[y * wide + x as usize];
        all[y as usize * wide + x as usize] = line(y, height, &at);
    }
    all
}

pub type Blurred = Vec<[f64; 4]>;

/// `over`, premultiplied, on `under`.
fn put(over: [f64; 4], under: [f64; 4]) -> [f64; 4] {
    std::array::from_fn(|k| over[k] + under[k] * (1.0 - over[3] / 255.0))
}

/// The translucent white of [`bar`].
const GLASS: [f64; 4] = [64.0; 4];

/// How far `shown` is from `expected` over `part` (px of the scene), of 255.
fn off(shown: &Pixels, expected: &Blurred, part: [f64; 4], zoom: f64) -> f64 {
    let [x, y, width, height] = part.map(|v| (v * zoom).round() as u32);
    let mut most = 0.0_f64;
    for (x, y) in (y..y + height).flat_map(|y| (x..x + width).map(move |x| (x, y))) {
        let expected = expected[(y * shown.width + x) as usize];
        for (shown, expected) in shown.at(x, y).iter().zip(expected) {
            most = most.max((f64::from(*shown) - expected).abs());
        }
    }
    most
}

fn over_all(blurred: &Blurred, over: [f64; 4]) -> Blurred {
    blurred.iter().map(|&under| put(over, under)).collect()
}

fn clipped() -> Value {
    json!({"clip":true})
}

#[test]
fn a_bar_shows_what_is_behind_it_blurred() {
    let places = [
        // In the middle, over text and the image; along an edge; in a corner; all of it.
        ([40.0, 120.0, 120.0, 60.0], 8.0),
        ([0.0, 190.0, 200.0, 50.0], 12.0),
        ([120.0, 180.0, 80.0, 60.0], 5.0),
        ([0.0, 0.0, 200.0, 240.0], 20.0),
        // Finer than the pixels at 100 % show well, and wider than the frame.
        ([40.0, 120.0, 120.0, 60.0], 2.0),
        ([0.0, 210.0, 200.0, 30.0], 60.0),
    ];
    for (i, (place, radius)) in places.into_iter().enumerate() {
        for zoom in [1.0, 2.0, 3.0] {
            let bare = cpu(&shown(screen(clipped()), zoom), size(zoom));
            let bars = [bar("bar", "frame", place, 0.0, backdrop(radius))];
            let bars = shown(with(screen(clipped()), bars), zoom);
            let name = format!("bar-{i}-{zoom}");
            let drawn = both(&name, &bars, size(zoom), PARITY);
            let expected = over_all(&gaussian(&bare, radius, zoom, true, place), GLASS);
            let off = off(&drawn, &expected, place, zoom);
            assert!(off <= 8.0, "{name}: {off}");
            // Beside it nothing changed.
            let beside = place != [0.0, 0.0, 200.0, 240.0];
            assert!(!beside || drawn.at(20, 4) == bare.at(20, 4), "{name}");
        }
    }
}

/// Images that are paints: of a box, repeated and once, and of a vector.
#[test]
fn images_in_fills_show_behind_a_bar_as_large_as_they_are() {
    let place = [20.0, 20.0, 160.0, 200.0];
    let paint = |id: &str, more: Value| {
        let mut paint = json!({"type":"image","assetId":id});
        let more = more.as_object().unwrap().clone();
        paint.as_object_mut().unwrap().extend(more);
        paint
    };
    let boxed = |paint: Value| {
        let look = json!({"fill":"transparent","extraFills":[paint]});
        node(
            "a",
            Some("frame"),
            "rectangle",
            [10.0, 10.0, 180.0, 220.0],
            look,
        )
    };
    let vector = json!({"viewBox":[0,0,18,22],"parts":[{"d":"M0 0h18v22h-18z"}],
        "fill":paint(TILES, json!({}))});
    let bounds = [10.0, 10.0, 180.0, 220.0];
    let icon = node(
        "a",
        Some("frame"),
        "vector",
        bounds,
        json!({"vector":vector}),
    );
    for (name, filled) in [
        (
            "tiles",
            boxed(paint(TILES, json!({"fit":"tile","scale":0.13}))),
        ),
        ("cover", boxed(paint(TILES, json!({})))),
        ("dots", boxed(paint(DOTS, json!({"fit":"tile"})))),
        ("vector", icon),
    ] {
        for radius in [9.0, 12.0, 20.0, 36.0] {
            let bare = with(screen(clipped()).drain(..1).collect(), [filled.clone()]);
            let bars = with(
                bare.clone(),
                [bar("bar", "frame", place, 0.0, backdrop(radius))],
            );
            let bare = cpu(&shown(bare, 1.0), SIZE);
            let drawn = both(
                &format!("fills-{name}-{radius}"),
                &shown(bars, 1.0),
                SIZE,
                PARITY,
            );
            let expected = over_all(&gaussian(&bare, radius, 1.0, true, place), GLASS);
            let off = off(&drawn, &expected, place, 1.0);
            assert!(off <= 8.0, "{name} at {radius}: {off}");
        }
    }
}

/// A frame with round corners is cut to them when it is drawn, not in the picture: beside the
/// corners there would be something to see through.
#[test]
fn round_corners_of_the_frame_do_not_thin_a_bar() {
    let zoom = 2.0;
    let place = [0.0, 190.0, 200.0, 50.0];
    let bars = [bar("bar", "frame", place, 0.0, backdrop(9.0))];
    let round = json!({"clip":true,"radius":34});
    let drawn = both(
        "bar-round",
        &shown(with(screen(round), bars), zoom),
        size(zoom),
        PARITY,
    );
    let bare = cpu(&shown(screen(clipped()), zoom), size(zoom));
    let mut expected = over_all(&gaussian(&bare, 9.0, zoom, true, place), GLASS);
    let mut inside = 0;
    for (expected, drawn) in expected.iter_mut().zip(drawn.rgba.as_chunks::<4>().0) {
        // The corner itself is empty, and thin along its curve.
        match drawn[3] {
            255 => inside += 1,
            _ => *expected = drawn.map(f64::from),
        }
    }
    assert!(inside < 400 * 480 - 800, "there are corners");
    let off = off(&drawn, &expected, place, zoom);
    assert!(off <= 8.0, "{off}");
}

/// The backdrop ends where the fill does, along the curve of `cornerSmoothing`.
#[test]
fn a_bar_with_smoothed_corners_is_cut_along_them() {
    let (zoom, radius) = (2.0, 6.0);
    let place = [30.0, 90.0, 140.0, 110.0];
    let smooth = |smoothing: f64, more: Value| {
        let mut look = json!({"cornerSmoothing":smoothing});
        let more = more.as_object().unwrap().clone();
        look.as_object_mut().unwrap().extend(more);
        // Twice the radius is what a corner takes of an edge.
        bar("bar", "frame", place, 26.0, look)
    };
    // How much of each pixel the bar covers, of 255.
    let covered = |smoothing: f64| {
        let ground = json!({"fill":"transparent"});
        let frame = node("frame", None, "frame", [0.0, 0.0, 200.0, 240.0], ground);
        let solid = smooth(smoothing, json!({"fill":"#ff0000"}));
        cpu(&shown(vec![frame, solid], zoom), size(zoom))
    };
    let bare = cpu(&shown(screen(clipped()), zoom), size(zoom));
    let nodes = with(screen(clipped()), [smooth(1.0, backdrop(radius))]);
    let drawn = both("bar-smooth", &shown(nodes, zoom), size(zoom), PARITY);
    let expected = over_all(&gaussian(&bare, radius, zoom, true, place), GLASS);
    let (shape, round) = (covered(1.0), covered(0.0));
    let mut between = 0;
    for (x, y) in (0..drawn.height).flat_map(|y| (0..drawn.width).map(move |x| (x, y))) {
        let here = drawn.at(x, y);
        let wanted = match shape.at(x, y)[3] {
            0 => bare.at(x, y).map(f64::from),
            255 => expected[(y * drawn.width + x) as usize],
            _ => continue,
        };
        let off = (0..4).map(|k| (f64::from(here[k]) - wanted[k]).abs());
        assert!(
            off.fold(0.0, f64::max) <= 8.0,
            "({x}, {y}): {here:?}, not {wanted:?}"
        );
        between += usize::from(shape.at(x, y)[3].abs_diff(round.at(x, y)[3]) > 128);
    }
    assert!(between > 40, "{between} pixels tell it from round corners");
}

#[test]
fn a_bar_at_the_edge_does_not_fade_and_keeps_its_shape() {
    let root = json!({"clip":true,"radius":30,"fill":"#2255ff"});
    let card = json!({"fill":"#ffcc00"});
    let nodes = |look: Value| {
        let frame = node(
            "frame",
            None,
            "frame",
            [0.0, 0.0, 200.0, 240.0],
            root.clone(),
        );
        let card = node(
            "a",
            Some("frame"),
            "rectangle",
            [0.0, 0.0, 200.0, 120.0],
            card.clone(),
        );
        let place = [0.0, 180.0, 200.0, 60.0];
        shown(
            vec![frame, card, bar("bar", "frame", place, 24.0, look)],
            1.0,
        )
    };
    let drawn = both("bar-edge", &nodes(backdrop(16.0)), SIZE, PARITY);
    // One blue behind all of it, up to the corners, whose pixels are the frame's own.
    let blue = put(GLASS, [34.0, 85.0, 255.0, 255.0]).map(|v| v.round() as u8);
    for at in [
        (0, 205),
        (199, 205),
        (100, 239),
        (100, 190),
        (14, 226),
        (185, 226),
    ] {
        let here = drawn.at(at.0, at.1);
        let off = (0..4).map(|k| here[k].abs_diff(blue[k])).max();
        assert!(off <= Some(2), "{at:?}: {here:?}, not {blue:?}");
    }
    assert_eq!(drawn.at(1, 238)[3], 0);
    let plain = cpu(&nodes(json!({})), SIZE);
    assert_eq!(
        drawn.at(2, 182),
        plain.at(2, 182),
        "beside the bar's round corner"
    );
}

/// An icon whose stroke reaches out of its box, blurred itself and behind a bar.
#[test]
fn a_vector_is_blurred_with_all_of_its_ink() {
    let icon = |effects: Value| {
        let vector = json!({"viewBox":[0,0,24,24],"parts":[{"d":"M0 0L24 24M24 0L0 24"}],
            "stroke":{"color":"#d62456","width":8,"cap":"round","join":"round"}});
        let bounds = [70.0, 40.0, 60.0, 60.0];
        let mut icon = node(
            "icon",
            Some("frame"),
            "vector",
            bounds,
            json!({"vector":vector}),
        );
        icon["effects"] = effects["effects"].clone();
        icon
    };
    let frame = |effects: Value| {
        let mut nodes = screen(clipped());
        nodes.truncate(1);
        with(nodes, [icon(effects)])
    };
    let zoom = 2.0;
    let sharp = frame(json!({"effects":[]}));
    let drawn = both("icon", &shown(frame(blur(5.0)), zoom), size(zoom), PARITY);
    let alone = {
        let mut icon = icon(json!({"effects":[]}));
        icon["parentId"] = json!(null);
        cpu(&shown(vec![icon], zoom), size(zoom))
    };
    // Its ink reaches 10 px out of its box, and the blur 15 more.
    let around = [44.0, 14.0, 112.0, 112.0];
    let under = cpu(&shown(sharp[..1].to_vec(), zoom), size(zoom));
    let layer = gaussian(&alone, 5.0, zoom, false, around);
    let pixels = layer.iter().zip(under.rgba.as_chunks::<4>().0);
    let expected = pixels.map(|(layer, under)| put(*layer, under.map(f64::from)));
    let far = off(&drawn, &expected.collect(), around, zoom);
    assert!(far <= 8.0, "{far}");
    let [r, g, ..] = drawn.at(2 * 62, 2 * 32);
    assert!(r > g, "there is some of it beside the box");

    let place = [60.0, 60.0, 90.0, 60.0];
    let bare = cpu(&shown(sharp.clone(), zoom), size(zoom));
    let nodes = with(sharp, [bar("bar", "frame", place, 0.0, backdrop(7.0))]);
    let drawn = both("icon-behind", &shown(nodes, zoom), size(zoom), PARITY);
    let expected = over_all(&gaussian(&bare, 7.0, zoom, true, place), GLASS);
    let far = off(&drawn, &expected, place, zoom);
    assert!(far <= 8.0, "{far}");
}

/// Only what was painted before it, and only within its group.
#[test]
fn behind_is_what_the_group_painted_before() {
    let zoom = 2.0;
    let place = [20.0, 60.0, 160.0, 90.0];
    // In two frames that clip, the inner one scrolled, with something over it all.
    let inner = [
        node(
            "page",
            Some("frame"),
            "frame",
            [10.0, 30.0, 180.0, 180.0],
            json!({"clip":true,"radius":16,"fill":"#eef2ff"}),
        ),
        node(
            "list",
            Some("page"),
            "frame",
            [10.0, 50.0, 180.0, 130.0],
            json!({"clip":true}),
        ),
        node(
            "row",
            Some("list"),
            "rectangle",
            [30.0, -40.0, 60.0, 160.0],
            json!({"fill":"#d62456"}),
        ),
        text("words", "list", [100.0, 80.0], "Lane 4 is free", 14.0),
    ];
    let after = [
        text("label", "bar", [40.0, 90.0], "Book now", 16.0),
        node(
            "badge",
            Some("frame"),
            "rectangle",
            [150.0, 130.0, 40.0, 40.0],
            json!({"fill":"#000000"}),
        ),
    ];
    let bare = with(screen(clipped()), inner);
    let expected = gaussian(
        &cpu(&shown(bare.clone(), zoom), size(zoom)),
        6.0,
        zoom,
        true,
        place,
    );
    let expected = over_all(&expected, GLASS);
    let nodes = with(bare, [bar("bar", "list", place, 0.0, backdrop(6.0))]);
    let drawn = both(
        "bar-nested",
        &shown(with(nodes, after), zoom),
        size(zoom),
        PARITY,
    );
    for clear in [[20.0, 60.0, 160.0, 28.0], [20.0, 118.0, 120.0, 30.0]] {
        let off = off(&drawn, &expected, clear, zoom);
        assert!(off <= 8.0, "{off}");
    }

    // In a group at half strength only the group counts, which has nothing at the left.
    let group = |look: Value| {
        let red = json!({"fill":"#d62456"});
        [
            node(
                "group",
                Some("frame"),
                "group",
                [20.0, 60.0, 160.0, 90.0],
                json!({"opacity":0.5}),
            ),
            node(
                "red",
                Some("group"),
                "rectangle",
                [100.0, 60.0, 80.0, 90.0],
                red,
            ),
            bar("bar", "group", place, 0.0, look),
        ]
    };
    let shown_with = |look| shown(with(screen(clipped()), group(look)), 1.0);
    // So does a blurred layer.
    let soft = |look: Value| {
        let mut nodes = group(look);
        nodes[0]["opacity"] = json!(1);
        nodes[0]["effects"] = blur(1.5)["effects"].clone();
        cpu(&shown(with(screen(clipped()), nodes), 1.0), SIZE)
    };
    let (glass, plain) = (soft(backdrop(6.0)), soft(json!({})));
    assert_eq!(glass.at(30, 90), plain.at(30, 90));
    assert_ne!(glass.at(97, 90), plain.at(97, 90));
    let glass = both("bar-half", &shown_with(backdrop(6.0)), SIZE, PARITY);
    let plain = cpu(&shown_with(json!({})), SIZE);
    assert_eq!(glass.at(30, 90), plain.at(30, 90));
    // The same red, once; the glass over it is rounded in its picture.
    let (red, other) = (glass.at(150, 90), plain.at(150, 90));
    assert!(
        (0..4).all(|k| red[k].abs_diff(other[k]) <= 1),
        "{red:?}, not {other:?}"
    );
    assert_ne!(glass.at(97, 90), plain.at(97, 90), "it comes over the edge");
    // The bar's own opacity cuts nothing off.
    let mut faint = bar("bar", "frame", place, 0.0, backdrop(6.0));
    faint["opacity"] = json!(0.5);
    let drawn = both(
        "bar-faint",
        &shown(with(screen(clipped()), [faint]), zoom),
        size(zoom),
        PARITY,
    );
    let bare = cpu(&shown(screen(clipped()), zoom), size(zoom));
    let blurred = over_all(&gaussian(&bare, 6.0, zoom, true, place), GLASS);
    let pixels = bare.rgba.as_chunks::<4>().0.iter().zip(blurred);
    let half =
        pixels.map(|(under, over)| std::array::from_fn(|k| (f64::from(under[k]) + over[k]) / 2.0));
    let off = off(&drawn, &half.collect::<Vec<_>>(), place, zoom);
    assert!(off <= 6.0, "{off}");
}

#[test]
fn a_bar_over_another_shows_that_one() {
    let zoom = 2.0;
    let first = || bar("a", "frame", [0.0, 100.0, 200.0, 70.0], 0.0, backdrop(4.0));
    let bare = cpu(&shown(with(screen(clipped()), [first()]), zoom), size(zoom));
    let place = [50.0, 60.0, 100.0, 80.0];
    let second = bar("b", "frame", place, 0.0, backdrop(10.0));
    let nodes = with(screen(clipped()), [first(), second]);
    let drawn = both("bar-two", &shown(nodes, zoom), size(zoom), PARITY);
    let expected = over_all(&gaussian(&bare, 10.0, zoom, true, place), GLASS);
    let off = off(&drawn, &expected, place, zoom);
    assert!(off <= 8.0, "{off}");
}

#[test]
fn there_is_nothing_behind_a_bar_beyond_the_frame() {
    let frame = json!({"clip":false,"radius":20,"fill":"#2255ff"});
    let nodes = |look: Value| {
        let frame = node(
            "frame",
            None,
            "frame",
            [40.0, 40.0, 120.0, 120.0],
            frame.clone(),
        );
        // What a frame that does not clip has beside it is not behind the bar either.
        let beside = node(
            "out",
            Some("frame"),
            "rectangle",
            [150.0, 90.0, 40.0, 40.0],
            json!({"fill":"#ff0000"}),
        );
        shown(
            vec![
                frame,
                beside,
                bar("bar", "frame", [20.0, 80.0, 175.0, 90.0], 0.0, look),
            ],
            1.0,
        )
    };
    let glass = both("bar-beyond", &nodes(backdrop(10.0)), SIZE, PARITY);
    let plain = cpu(&nodes(json!({})), SIZE);
    for (x, y) in [(30, 100), (100, 165), (175, 100), (42, 158)] {
        assert_eq!(glass.at(x, y), plain.at(x, y), "{x}, {y}");
    }
    assert_ne!(glass.at(155, 85), plain.at(155, 85));
}

#[test]
fn a_blurred_layer_is_one_picture_with_all_that_is_in_it() {
    for (radius, zoom, opacity) in [
        (3.0, 1.0, 1.0),
        (3.0, 2.0, 1.0),
        (3.0, 3.0, 0.4),
        (14.0, 2.0, 1.0),
    ] {
        let mut nodes = screen(json!({"clip":true}));
        nodes[1]["effects"] = blur(radius)["effects"].clone();
        nodes[1]["opacity"] = json!(opacity);
        let name = format!("layer-{radius}-{zoom}");
        let drawn = both(&name, &shown(nodes.clone(), zoom), size(zoom), PARITY);
        // The card by itself, blurred, between what is under it and what comes after.
        let is_card = |n: &Value| n["id"] == "card0" || n["parentId"] == "card0";
        let mut card: Vec<Value> = nodes.iter().filter(|n| is_card(n)).cloned().collect();
        card[0].as_object_mut().unwrap().remove("effects");
        card[0]["opacity"] = json!(1);
        card[0]["parentId"] = json!(null);
        let card = cpu(&shown(card, zoom), size(zoom));
        let under = cpu(&shown(nodes[..1].to_vec(), zoom), size(zoom));
        let layer = gaussian(&card, radius, zoom, false, [0.0, 0.0, 200.0, 54.0]);
        let pixels = layer.iter().zip(under.rgba.as_chunks::<4>().0);
        let expected: Vec<_> = pixels
            .map(|(layer, under)| put(layer.map(|v| v * opacity), under.map(f64::from)))
            .collect();
        // Up to the next card and its shadow.
        let off = off(&drawn, &expected, [0.0, 0.0, 200.0, 54.0], zoom);
        assert!(off <= 8.0, "{name}: {off}");
    }
}

/// A picture may show others: they are there first.
#[test]
fn pictures_are_in_pictures() {
    let nodes = |inner: bool, outer: bool| {
        let effects = |on: bool, effect: Value| if on { effect } else { json!({}) };
        let mut group = json!({"fill":"#ffffff","radius":12});
        let blurred = effects(outer, blur(5.0)).as_object().unwrap().clone();
        group.as_object_mut().unwrap().extend(blurred);
        let more = [
            node(
                "group",
                Some("frame"),
                "frame",
                [30.0, 60.0, 140.0, 120.0],
                group,
            ),
            node(
                "red",
                Some("group"),
                "rectangle",
                [40.0, 70.0, 60.0, 100.0],
                json!({"fill":"#d62456"}),
            ),
            bar(
                "bar",
                "group",
                [50.0, 90.0, 110.0, 50.0],
                8.0,
                effects(inner, backdrop(9.0)),
            ),
            // Over it all, a second one.
            bar(
                "top",
                "frame",
                [0.0, 150.0, 200.0, 60.0],
                0.0,
                effects(outer, backdrop(4.0)),
            ),
        ];
        shown(with(screen(clipped()), more), 2.0)
    };
    let all = both("nested", &nodes(true, true), size(2.0), PARITY);
    for other in [nodes(false, true), nodes(true, false)] {
        assert!(all.apart(&cpu(&other, size(2.0))).beyond > 1000);
    }
}

#[test]
fn effects_without_an_effect_change_nothing() {
    let plain = cpu(&shown(screen(clipped()), 1.0), SIZE);
    // Behind the root frame there is nothing, and a backdrop with an opaque fill is hidden.
    for (i, effect) in [
        (0, backdrop(9.0)),
        (1, backdrop(9.0)),
        (1, json!({"effects":[]})),
    ] {
        let mut nodes = screen(clipped());
        nodes[i]["effects"] = effect["effects"].clone();
        let apart = plain.apart(&cpu(&shown(nodes, 1.0), SIZE));
        assert_eq!(apart.most, 0, "{i}: {apart:?}");
    }
    // Beyond the limit, the fills are left.
    let place = |i: usize| [2.0 + 6.0 * i as f64, 60.0, 5.0, 60.0];
    let bars = |look: Value| {
        let bars = (0..33).map(|i| bar(&format!("b{i}"), "frame", place(i), 0.0, look.clone()));
        cpu(&shown(with(screen(clipped()), bars), 1.0), SIZE)
    };
    let (glass, bare) = (bars(backdrop(4.0)), bars(json!({})));
    let differs = |i: usize| {
        (60..120).any(|y| {
            let x = place(i)[0] as u32 + 2;
            glass.at(x, y) != bare.at(x, y)
        })
    };
    assert!(differs(31) && !differs(32));
}

/// Parts of a view, whose encoder leaves out what is out of sight, and direct drawing.
#[test]
fn parts_of_a_view_are_the_view() {
    let zoom = 1.5;
    let mut nodes = screen(json!({"clip":true,"radius":24}));
    nodes[5]["effects"] = blur(4.0)["effects"].clone();
    let bars = [
        bar(
            "bar",
            "frame",
            [0.0, 100.0, 200.0, 60.0],
            0.0,
            backdrop(7.0),
        ),
        bar(
            "pill",
            "frame",
            [30.0, 200.0, 140.0, 30.0],
            15.0,
            backdrop(12.0),
        ),
    ];
    let nodes = with(nodes, bars);
    let whole = cpu(&shown(nodes.clone(), zoom), size(zoom));
    let wide = u32::from(size(zoom).0);
    for direct in [false, true] {
        for top in (0..340).step_by(20) {
            let mut part = shown(nodes.clone(), zoom);
            let height = 20;
            part.camera = Affine::translate((0.0, -f64::from(top))) * part.camera;
            part.options = EncodeOptions {
                viewport: Some(Rect::new(0.0, 0.0, wide.into(), height.into())),
                direct,
                elide_clips: direct,
                ..EncodeOptions::default()
            };
            let part = both(
                &format!("part-{top}-{direct}"),
                &part,
                (wide as u16, height),
                PARITY,
            );
            let row =
                |pixels: &Pixels, y: u32| (0..wide).map(|x| pixels.at(x, y)).collect::<Vec<_>>();
            for y in 0..u32::from(height) {
                let pairs = row(&part, y).into_iter().zip(row(&whole, top + y));
                let far = pairs.map(|(a, b)| (0..4).map(|k| a[k].abs_diff(b[k])).max());
                // The shadows' filters start on another grid.
                assert!(far.max().flatten() <= Some(3), "{direct}: row {}", top + y);
            }
        }
    }
}

/// A blur is of all that a text draws, also outside of its box, and of images that only an outline
/// or a stroke has.
#[test]
fn a_blur_takes_in_outline_shadow_and_painted_strokes() {
    let sky = json!({"type":"image","assetId":SKY,"fit":"fit"});
    let nodes = |blurred: bool| {
        let mut title = text("title", "frame", [30.0, 40.0], "Swim", 36.0);
        title["textStroke"] = json!({"paint":sky,"width":3,"align":"outside"});
        title["textShadow"] = json!([{"x":0,"y":80,"color":"#7a2ad0"}]);
        let gray = "#888888";
        let look = json!({"radius":12,"stroke":{"color":[gray, gray, gray, gray],"paint":sky,
            "width":[8, 8, 8, 8],"align":"outside"}});
        let mut ring = node(
            "ring",
            Some("frame"),
            "rectangle",
            [60.0, 190.0, 90.0, 30.0],
            look,
        );
        if blurred {
            for node in [&mut title, &mut ring] {
                node["effects"] = blur(3.0)["effects"].clone();
            }
        }
        let bounds = [0.0, 0.0, 200.0, 240.0];
        let frame = node("frame", None, "frame", bounds, json!({}));
        shown(vec![frame, title, ring], 1.0)
    };
    let soft = both("dressed", &nodes(true), SIZE, PARITY);
    let sharp = cpu(&nodes(false), SIZE);
    let all = [0.0, 0.0, 200.0, 240.0];
    let far = off(&soft, &gaussian(&sharp, 3.0, 1.0, false, all), all, 1.0);
    println!("{far} of 255");
    assert!(far < 8.0, "{far}");
    // The outline left of the first letter, the shadow 80 px below, and the ring.
    for at in [(29, 65), (60, 145), (56, 205)] {
        assert!(soft.at(at.0, at.1)[3] > 30, "{at:?}");
    }
}

/// Everything on one sheet to look at, as both backends draw it.
#[test]
fn a_sheet_of_blurs() {
    let mut nodes = screen(json!({"clip":true,"radius":24}));
    nodes[5]["effects"] = blur(3.0)["effects"].clone();
    let more = [
        bar(
            "bar",
            "frame",
            [0.0, 182.0, 200.0, 58.0],
            0.0,
            backdrop(9.0),
        ),
        text("home", "bar", [84.0, 200.0], "Home", 13.0),
        bar(
            "pill",
            "frame",
            [60.0, 24.0, 120.0, 34.0],
            17.0,
            backdrop(5.0),
        ),
        text("search", "pill", [76.0, 31.0], "Search lanes", 12.0),
    ];
    both("sheet", &shown(with(nodes, more), 3.0), size(3.0), PARITY);
}
