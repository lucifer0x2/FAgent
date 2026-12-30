//! The kinds of paint a box takes beyond a solid and the first two gradients (Task 65, P1).
use crate::support::{both, cpu, gpu, node, Drawn, Picture, Pixels, PARITY};
use fagent_paint_vello::vello_common::kurbo::Rect;
use fagent_paint_vello::{shrunk, Image, Painter};
use serde_json::{json, Value};

const SIZE: (u16, u16) = (240, 200);
/// 200 × 160 px around (120, 100).
const BOX: [f64; 4] = [20.0, 20.0, 200.0, 160.0];

/// Quarters: red, green; blue, half transparent yellow. 40 × 20.
fn quarters() -> (&'static str, u32, u32, Vec<u8>) {
    let of = |x: u32, y: u32| match (x < 20, y < 10) {
        (true, true) => [255, 0, 0, 255],
        (false, true) => [0, 255, 0, 255],
        (true, false) => [0, 0, 255, 255],
        (false, false) => [128, 128, 0, 128],
    };
    let rgba = (0..20).flat_map(|y| (0..40).flat_map(move |x| of(x, y)));
    ("quarters", 40, 20, rgba.collect())
}

fn drawn(nodes: Vec<Value>) -> Drawn {
    let mut drawn = Drawn::new(nodes);
    drawn.assets.push(quarters());
    drawn
}

/// As the scene has a fill that Canvas2D does not know.
fn over(fill: Value) -> Value {
    json!({"fill":"transparent","extraFills":[fill]})
}

fn filled(fill: Value) -> Drawn {
    drawn(vec![node("a", None, "rectangle", BOX, over(fill))])
}

/// A ring and a bar across it, with a hole, over the whole box: 24 units are 160 px, centered, so
/// the view box starts at (40, 20).
fn icon(fill: Value) -> Value {
    let parts = json!([
        {"d":"M12 1a11 11 0 1 0 0 22a11 11 0 1 0 0-22zM12 7a5 5 0 1 1 0 10a5 5 0 1 1 0-10z",
            "fillRule":"evenodd"},
        {"d":"M10 10h4v4h-4z","fill":"#13182a"}]);
    let vector = json!({"viewBox":[0,0,24,24],"fill":fill,"parts":parts});
    node(
        "icon",
        None,
        "vector",
        BOX,
        json!({"vector":vector,"fill":"transparent"}),
    )
}

fn image(more: Value) -> Value {
    let mut image = json!({"type":"image","assetId":"quarters"});
    image
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    image
}

/// Red to blue.
fn stops() -> Value {
    json!([[0, "#ff0000"], [1, "#0000ff"]])
}

fn near(a: [u8; 4], b: [u8; 4], most: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= most)
}

#[test]
fn a_conic_gradient_starts_at_its_angle_and_center() {
    let quarter = json!([
        [0, "#ff0000"],
        [0.25, "#ff0000"],
        [0.25, "#00ff00"],
        [1, "#0000ff"]
    ]);
    let shown = both(
        "conic-fill",
        &filled(json!({"type":"conic","stops":quarter})),
        SIZE,
        PARITY,
    );
    assert_eq!(shown.at(150, 60), [255, 0, 0, 255], "the first quarter");
    assert!(shown.at(150, 104)[1] > 245, "then green");
    assert!(shown.at(118, 30)[2] > 240, "blue at the end");
    let fill = json!({"type":"conic","angle":90,"center":[0,0.5],"stops":quarter});
    let shown = both("conic-turned", &filled(fill), SIZE, PARITY);
    // From the middle of the left side everything is on the right: only the last quarter, above,
    // and the first, below.
    assert_eq!(shown.at(100, 120), [255, 0, 0, 255]);
    let above = shown.at(100, 60);
    assert!(above[0] == 0 && above[2] > 150, "{above:?}");
}

#[test]
fn a_linear_gradient_runs_between_its_handles() {
    let fill = json!({"type":"linear","from":[0.25,0],"to":[0.75,0],"stops":stops()});
    let shown = both("handles", &filled(fill), SIZE, PARITY);
    assert_eq!(shown.at(60, 100), [255, 0, 0, 255], "before the first");
    assert_eq!(shown.at(180, 100), [0, 0, 255, 255], "after the last");
    assert!(near(shown.at(120, 100), [127, 0, 128, 255], 3));
    // The corners of a box that is not square: the colors run along the line, in px.
    let fill = json!({"type":"linear","from":[0,0],"to":[1,1],"stops":stops()});
    let shown = both("handles-corner", &filled(fill), SIZE, PARITY);
    assert!(near(shown.at(120, 100), [127, 0, 128, 255], 3));
    // Along the line across it, at a right angle.
    assert!(near(shown.at(120 + 40, 100 - 50), [127, 0, 128, 255], 3));

    // The default direction in handles.
    let css = json!({"type":"linear","stops":stops()});
    let handles = json!({"type":"linear","from":[0.5,0],"to":[0.5,1],"stops":stops()});
    let [css, handles] = [css, handles].map(|fill| cpu(&filled(fill), SIZE));
    assert_eq!(css.apart(&handles).most, 0);
}

#[test]
fn a_radial_gradient_turns_about_its_center() {
    let ellipse = |angle: i32| {
        // White out to 70 and 20 px.
        let sharp = json!([
            [0, "#ffffff"],
            [0.5, "#ffffff"],
            [0.5, "#000000"],
            [1, "#000000"]
        ]);
        json!({"type":"radial","radius":[140,40],"angle":angle,"stops":sharp})
    };
    let shown = both("radial-turned", &filled(ellipse(90)), SIZE, PARITY);
    assert!(shown.at(120, 160)[0] > 250 && shown.at(120, 40)[0] > 250);
    assert!(shown.at(150, 100)[0] < 5);
    let shown = both("radial-slanted", &filled(ellipse(45)), SIZE, PARITY);
    // Clockwise: down on the right.
    assert!(shown.at(160, 140)[0] > 250 && shown.at(160, 60)[0] < 5);
    let [full, none] = [360, 0].map(|angle| cpu(&filled(ellipse(angle)), SIZE));
    assert_eq!(full.apart(&none).beyond, 0);
}

/// The color where the diamond is `t` of the way out, by the definition: |x| / rx + |y| / ry.
fn diamond_at(x: f64, y: f64) -> [u8; 4] {
    let t = (((x + 0.5 - 120.0) / 200.0).abs() + ((y + 0.5 - 100.0) / 160.0).abs()).min(1.0);
    let blue = (t * 255.0).round() as u8;
    [255 - blue, 0, blue, 255]
}

#[test]
fn a_diamond_gradient_has_no_seams() {
    let fill = json!({"type":"diamond","stops":stops()});
    let shown = both("diamond-fill", &filled(fill), SIZE, PARITY);
    for y in 21..179 {
        for x in 21..219 {
            let (at, expected) = (shown.at(x, y), diamond_at(x.into(), y.into()));
            assert!(near(at, expected, 3), "{x}, {y}: {at:?} {expected:?}");
        }
    }
    // The last color reaches the farthest corner, and only that.
    assert!(near(shown.at(21, 21), [2, 0, 253, 255], 3));

    // Between pixels, turned, and with an alpha: nothing shines through along the seams.
    let clear = json!([[0, "#ff000080"], [1, "#ff000080"]]);
    for (name, center, angle, alpha) in [
        ("diamond-between", json!([0.5013, 0.4989]), 0, 255),
        ("diamond-turned", json!([0.5013, 0.4989]), 33, 255),
        ("diamond-clear", json!([0.5, 0.5]), 33, 128),
        ("diamond-outside", json!([1.3, -0.2]), 0, 255),
    ] {
        let stops = if alpha == 255 { stops() } else { clear.clone() };
        let fill = json!({"type":"diamond","center":center,"radius":[90,60],"angle":angle,
            "stops":stops});
        let shown = both(name, &filled(fill), SIZE, PARITY);
        for y in 21..179 {
            for x in 21..219 {
                let at = shown.at(x, y)[3];
                assert!(at.abs_diff(alpha) <= 2, "{name} {x}, {y}: {at}");
            }
        }
    }
}

#[test]
fn stops_fade_like_css_in_every_gradient() {
    // Premultiplied: halfway to a transparent black the red is still a pure red.
    let fade = json!([[0, "#ff0000"], [1, "#00000000"]]);
    for (kind, x, y) in [
        ("conic", 120, 150),
        ("diamond", 170, 60),
        ("radial", 191, 100),
    ] {
        let fill = json!({"type":kind,"stops":fade});
        let shown = both(&format!("fade-{kind}"), &filled(fill), SIZE, PARITY);
        let at = shown.at(x, y);
        assert!(
            at[3].abs_diff(127) < 6 && at[0].abs_diff(at[3]) <= 1,
            "{kind}: {at:?}"
        );
        assert_eq!([at[1], at[2]], [0, 0], "{kind}");
    }
}

/// The acceptance of the package: the same picture as an image node with that `fit`.
#[test]
fn an_image_fill_is_an_image_node() {
    let crop = json!({"x":0.25,"y":0,"width":0.5,"height":0.5});
    for scale in [1.0, 0.37, 2.6] {
        let size = (240.0 * scale, 200.0 * scale);
        let size = (size.0 as u16, size.1 as u16);
        for fit in ["cover", "contain", "fit"] {
            for (crop, name) in [(Value::Null, "whole"), (crop.clone(), "crop")] {
                let mut paint = image(json!({ "fit": fit }));
                if !crop.is_null() {
                    paint["crop"] = crop.clone();
                }
                let mut look = over(paint);
                look["radius"] = json!(24);
                let fill = drawn(vec![node("a", None, "rectangle", BOX, look)]);
                let look = json!({"assetId":"quarters","fit":fit,"crop":crop,"radius":24});
                let own = drawn(vec![node("a", None, "image", BOX, look)]);
                let [fill, own] = [fill, own].map(|mut drawn| {
                    drawn.scale = scale;
                    drawn
                });
                let name = format!("image-{fit}-{name}-{scale}");
                let shown = both(&name, &fill, size, PARITY);
                let own = cpu(&own, size);
                // The straight edges of the box are between pixels at other scales, where a node
                // cuts twice: its clip and its image end there.
                let [left, top, width, height] = BOX;
                let ends = [left, left + width, top, top + height].map(|end| end * scale);
                let on_edge = |at: u32, ends: &[f64]| {
                    let at = f64::from(at) + 0.5;
                    scale != 1.0 && ends.iter().any(|end| (at - end).abs() < 1.0)
                };
                for y in (0..own.height).filter(|y| !on_edge(*y, &ends[2..])) {
                    for x in (0..own.width).filter(|x| !on_edge(*x, &ends[..2])) {
                        let (fill, own) = (shown.at(x, y), own.at(x, y));
                        assert!(near(fill, own, 1), "{name} {x}, {y}: {fill:?} {own:?}");
                    }
                }
            }
        }
    }
    let shown = cpu(&filled(image(json!({"fit":"contain"}))), SIZE);
    // 200 × 100 in the middle, nothing over and under it.
    assert_eq!(
        (shown.at(120, 40)[3], shown.at(60, 60)),
        (0, [255, 0, 0, 255])
    );
    let shown = cpu(&filled(image(json!({}))), SIZE);
    assert_eq!(shown.at(30, 30), [255, 0, 0, 255], "cover without a fit");
}

/// As in CSS, where a gradient has no length there is its last stop: a line has a stroke and no height.
#[test]
fn a_gradient_without_a_length_is_its_last_stop() {
    let blue = [0, 0, 255, 255];
    for (paint, even) in [
        (json!({"type":"linear","stops":stops()}), true),
        (json!({"type":"linear","angle":0,"stops":stops()}), true),
        (
            json!({"type":"linear","from":[0.5,0],"to":[0.5,1],"stops":stops()}),
            true,
        ),
        (json!({"type":"radial","stops":stops()}), true),
        (json!({"type":"diamond","stops":stops()}), true),
        (json!({"type":"linear","angle":90,"stops":stops()}), false),
        (json!({"type":"radial","radius":40,"stops":stops()}), false),
    ] {
        let stroke = json!({"align":"center","width":[8,8,8,8],"color":["#888","#888","#888","#888"],
            "paint":paint});
        let look = json!({"fill":"transparent","stroke":stroke});
        let line = drawn(vec![node(
            "a",
            None,
            "rectangle",
            [40.0, 60.0, 120.0, 0.0],
            look,
        )]);
        let shown = both("flat", &line, SIZE, PARITY);
        let seen = (40..160).map(|x| shown.at(x, 60));
        assert_eq!(seen.clone().all(|p| near(p, blue, 1)), even, "{paint}");
        assert!(seen.clone().all(|p| p[3] == 255), "{paint}");
    }
}

/// It is stretched over the outer edge of the stroke, as if the box went as far as that.
#[test]
fn an_image_on_a_stroke_covers_all_of_it() {
    let [x, y, w, h] = [50.0, 40.0, 140.0, 120.0];
    let line = |align: &str, width: [f64; 4], paint: &Value| {
        json!({"fill":"transparent","stroke":{"align":align,"width":width,"color":["#888","#888","#888","#888"],
            "paint":paint}})
    };
    let around = |width: [f64; 4], part: f64| {
        let [top, right, bottom, left] = width.map(|side| side * part);
        [x - left, y - top, w + left + right, h + top + bottom]
    };
    for (fit, crop) in [
        ("cover", None),
        ("fit", Some(json!({"x":0.25,"y":0,"width":0.5,"height":1}))),
    ] {
        let mut paint = image(json!({ "fit": fit }));
        crop.into_iter().for_each(|crop| paint["crop"] = crop);
        let even = [20.0; 4];
        let sides = [8.0, 30.0, 16.0, 40.0];
        let path = json!({"viewBox":[0,0,140,120],"parts":[{"d":"M0 0h140v120h-140z"}],
            "stroke":{"color":paint,"width":20,"cap":"butt","join":"miter"},"fill":"none"});
        let vector = json!({"vector":path,"fill":"transparent"});
        for (name, kind, look, outer) in [
            (
                "outside",
                "rectangle",
                line("outside", even, &paint),
                around(even, 1.0),
            ),
            (
                "sides",
                "rectangle",
                line("outside", sides, &paint),
                around(sides, 1.0),
            ),
            (
                "center",
                "rectangle",
                line("center", even, &paint),
                around(even, 0.5),
            ),
            (
                "inside",
                "rectangle",
                line("inside", even, &paint),
                [x, y, w, h],
            ),
            ("vector", "vector", vector, around(even, 0.5)),
        ] {
            let ring = drawn(vec![node("a", None, kind, [x, y, w, h], look)]);
            let shown = both(&format!("ring-{name}-{fit}"), &ring, SIZE, PARITY);
            let whole = cpu(
                &drawn(vec![node(
                    "a",
                    None,
                    "rectangle",
                    outer,
                    over(paint.clone()),
                )]),
                SIZE,
            );
            let mut seen = 0;
            for (py, px) in (0..200).flat_map(|py| (0..240).map(move |px| (py, px))) {
                let own = shown.at(px, py);
                if own[3] > 0 {
                    assert!(
                        near(own, whole.at(px, py), 1),
                        "{name} {fit} {px}, {py}: {own:?}"
                    );
                    seen += 1;
                }
            }
            assert!(seen > 3000, "{name}: {seen}");
        }
    }
}

#[test]
fn tiles_repeat_without_a_seam() {
    // Every tile is the same, so are the pixels a tile apart.
    let shown = both("tiles", &filled(image(json!({"fit":"tile"}))), SIZE, PARITY);
    for (x, y) in [(20, 20), (59, 39), (45, 31), (22, 38)] {
        let first = shown.at(x, y);
        for (right, down) in [(1, 0), (4, 7), (2, 3)] {
            assert_eq!(shown.at(x + 40 * right, y + 20 * down), first, "{x}, {y}");
        }
    }
    assert_eq!(
        shown.at(20, 20),
        [255, 0, 0, 255],
        "the first at the corner of the box"
    );
    assert_eq!(shown.at(55, 35), [128, 128, 0, 128], "with its alpha");

    // One color: at no scale is there a line between the tiles.
    for scale in [1.0, 0.31, 1.37, 3.3] {
        let mut plain = filled(image(json!({"fit":"tile","scale":0.73})));
        plain.assets = vec![("quarters", 7, 5, [40, 90, 160, 255].repeat(35))];
        plain.scale = scale;
        let size = ((240.0 * scale) as u16, (200.0 * scale) as u16);
        let shown = both(&format!("tiles-plain-{scale}"), &plain, size, PARITY);
        let inside = Rect::new(20.0, 20.0, 220.0, 180.0).inflate(-1.0, -1.0);
        let steps = |from: f64, to: f64| (from * scale).ceil() as u32 + 1..(to * scale) as u32 - 1;
        for y in steps(inside.y0, inside.y1) {
            for x in steps(inside.x0, inside.x1) {
                let at = shown.at(x, y);
                assert!(near(at, [40, 90, 160, 255], 1), "{scale}: {x}, {y}: {at:?}");
            }
        }
    }
}

#[test]
fn a_tile_has_its_size_at_any_scale() {
    for (tile, scale) in [(1.0, 1.7), (0.5, 1.0), (2.5, 0.6)] {
        let mut tiles = filled(image(json!({"fit":"tile","scale":tile})));
        tiles.scale = scale;
        let size = ((240.0 * scale) as u16, (200.0 * scale) as u16);
        let shown = both(&format!("tiles-{tile}-{scale}"), &tiles, size, PARITY);
        // In the tile in the second column and row.
        let at = |x: f64, y: f64| {
            let px = |tile_at: f64| ((20.0 + tile_at * tile) * scale) as u32;
            shown.at(px(40.0 + x), px(20.0 + y))
        };
        assert_eq!(at(10.0, 5.0), [255, 0, 0, 255], "{tile} {scale}");
        assert_eq!(at(30.0, 5.0), [0, 255, 0, 255], "{tile} {scale}");
        assert_eq!(at(10.0, 15.0), [0, 0, 255, 255], "{tile} {scale}");
    }
}

/// [`Drawn`] with every image averaged down to half its size.
struct Halved(Drawn);

impl Picture for Halved {
    fn draw<P: Painter>(&self, p: &mut P, images: Vec<Image>) {
        let sizes = self.0.images().into_iter();
        let images = images.into_iter().zip(sizes);
        let images = images.map(|(image, (width, height, _))| image.stretched(width, height));
        self.0.draw(p, images.collect());
    }

    fn images(&self) -> Vec<(u32, u32, Vec<u8>)> {
        let half = |(width, height, rgba): (u32, u32, Vec<u8>)| {
            let (rgba, width, height) = shrunk(&rgba, width, height, width / 2).unwrap();
            (width, height, rgba)
        };
        self.0.images().into_iter().map(half).collect()
    }
}

/// An image for which there is no room is averaged down, and drawn where the whole one is.
#[test]
fn an_image_with_fewer_pixels_is_as_large_as_the_whole_one() {
    for (name, fill) in [
        ("tile", image(json!({"fit":"tile","scale":1.5}))),
        ("cover", image(json!({"fit":"cover"}))),
        ("contain", image(json!({"fit":"contain"}))),
    ] {
        let whole = cpu(&filled(fill.clone()), SIZE);
        let halved = both(
            &format!("halved-{name}"),
            &Halved(filled(fill)),
            SIZE,
            PARITY,
        );
        // All but the pixels next to the edges between its colors.
        let apart = whole.apart(&halved);
        assert!(apart.share < 260.0, "{name}: {apart:?}");
        for (x, y) in [
            (27, 24),
            (42, 24),
            (27, 40),
            (100, 60),
            (150, 60),
            (100, 144),
        ] {
            assert!(
                near(whole.at(x, y), halved.at(x, y), 2),
                "{name} at {x}, {y}"
            );
        }
    }
}

#[test]
fn a_missing_image_shows_in_the_shape_it_fills() {
    let mut missing = filled(image(json!({})));
    missing.assets.clear();
    let shown = both("missing", &missing, SIZE, PARITY);
    assert_eq!(
        (shown.at(120, 100), shown.at(10, 10)[3]),
        ([255, 228, 230, 255], 0)
    );
}

/// A vector's own fill is placed in the box of the node, as in a box.
#[test]
fn an_icon_takes_every_paint_of_a_box() {
    let paints = [
        ("conic", json!({"type":"conic","angle":30,"stops":stops()})),
        (
            "diamond",
            json!({"type":"diamond","angle":20,"stops":stops()}),
        ),
        (
            "radial",
            json!({"type":"radial","radius":[90,40],"angle":40,"stops":stops()}),
        ),
        (
            "linear",
            json!({"type":"linear","from":[0,0],"to":[1,1],"stops":stops()}),
        ),
        ("cover", image(json!({}))),
        ("contain", image(json!({"fit":"contain"}))),
        ("tile", image(json!({"fit":"tile","scale":0.9}))),
    ];
    for (name, paint) in paints {
        for scale in [1.0, 1.7] {
            let size = ((240.0 * scale) as u16, (200.0 * scale) as u16);
            let mut drawn = drawn(vec![icon(paint.clone())]);
            drawn.scale = scale;
            let shown = both(&format!("icon-{name}-{scale}"), &drawn, size, PARITY);
            let mut of_box = filled(paint.clone());
            of_box.scale = scale;
            let of_box = cpu(&of_box, size);
            let at = |x: f64, y: f64| ((x * scale) as u32, (y * scale) as u32);
            // On the ring, between its edges.
            for (x, y) in [(66.0, 100.0), (120.0, 45.0), (171.0, 110.0), (155.0, 140.0)] {
                let (x, y) = at(x, y);
                let (icon, of_box) = (shown.at(x, y), of_box.at(x, y));
                assert!(near(icon, of_box, 2), "{name} {scale}: {icon:?} {of_box:?}");
            }
            let hole = at(100.0, 100.0);
            assert_eq!(shown.at(hole.0, hole.1)[3], 0, "{name}: the hole");
            let own = at(120.0, 100.0);
            assert_eq!(
                shown.at(own.0, own.1),
                [19, 24, 42, 255],
                "{name}: its own fill"
            );
        }
    }
    let mut missing = drawn(vec![icon(image(json!({})))]);
    missing.assets.clear();
    let shown = both("icon-missing", &missing, SIZE, PARITY);
    assert_eq!(shown.at(66, 100), [255, 228, 230, 255]);
}

/// All kinds in a frame that clips, under a translucent group.
fn board() -> Vec<Value> {
    let fills = [
        json!({"type":"conic","angle":20,"stops":[[0,"#ff2d55"],[0.5,"#ffcc00"],[1,"#ff2d5500"]]}),
        json!({"type":"diamond","angle":15,"stops":[[0,"#ffffff"],[0.6,"#7a2ad0"],[1,"#13182a80"]]}),
        json!({"type":"linear","from":[0.1,0.2],"to":[0.9,0.7],"stops":stops()}),
        json!({"type":"radial","angle":30,"radius":[40,16],"stops":[[0,"#34c759"],[1,"#34c75900"]]}),
        image(json!({"fit":"tile","scale":0.4})),
        image(json!({"fit":"contain"})),
    ];
    let mut nodes = vec![node(
        "f",
        None,
        "frame",
        [5.0, 5.0, 230.0, 190.0],
        json!({"fill":"#f3f4f6","clip":true,"radius":28}),
    )];
    for (i, fill) in fills.into_iter().enumerate() {
        let at = [
            -10.0 + 85.0 * (i % 3) as f64,
            -5.0 + 105.0 * (i / 3) as f64,
            78.0,
            95.0,
        ];
        let mut look = over(fill);
        look["radius"] = json!([18, 4, 18, 4]);
        look["opacity"] = json!(if i % 2 == 0 { 1.0 } else { 0.7 });
        nodes.push(node(&i.to_string(), Some("f"), "rectangle", at, look));
    }
    // An icon over the edge of the frame, in two layers of its own.
    let mut last = icon(json!({"type":"diamond","angle":15,"stops":stops()}));
    last["parentId"] = json!("f");
    last["bounds"] = json!({"x":180,"y":130,"width":70,"height":70});
    last["opacity"] = json!(0.8);
    nodes.push(last);
    nodes
}

#[test]
fn a_board_and_an_export_look_alike() {
    for scale in [1.0, 1.5] {
        let size = ((240.0 * scale) as u16, (200.0 * scale) as u16);
        let with = |direct: bool, viewport: Option<Rect>| {
            let mut drawn = drawn(board());
            drawn.scale = scale;
            drawn.options.direct = direct;
            drawn.options.viewport = viewport;
            drawn
        };
        let layered = both(&format!("board-{scale}"), &with(false, None), size, PARITY);
        let direct = both(
            &format!("board-direct-{scale}"),
            &with(true, None),
            size,
            PARITY,
        );
        let apart = layered.apart(&direct);
        assert!(apart.most <= 8, "{scale}: {apart:?}");

        // A part of it, culled, is the same part.
        let view = Rect::new(60.0, 40.0, 150.0, 120.0);
        let culled = cpu(&with(false, Some(view)), size);
        assert_eq!(part(&layered, view), part(&culled, view), "{scale}");
    }
}

fn part(of: &Pixels, view: Rect) -> Vec<[u8; 4]> {
    let rows = view.y0 as u32..view.y1 as u32;
    rows.flat_map(|y| (view.x0 as u32..view.x1 as u32).map(move |x| (x, y)))
        .map(|(x, y)| of.at(x, y))
        .collect()
}

/// Not a test of its own: everything on one sheet, to look at (`FAGENT_PICTURES`).
#[test]
fn sheet() {
    let palette = json!([
        [0, "#ff2d55"],
        [0.33, "#ffcc00"],
        [0.66, "#34c759"],
        [1, "#ff2d55"]
    ]);
    let two = json!([[0, "#ffffff"], [0.5, "#ff2d55"], [1, "#13182a"]]);
    let fade = json!([[0, "#7a2ad0"], [1, "#7a2ad000"]]);
    let fills = [
        json!({"type":"linear","from":[0.2,0.1],"to":[0.7,0.9],"stops":two}),
        json!({"type":"radial","radius":[90,30],"angle":35,"stops":two}),
        json!({"type":"conic","stops":palette}),
        json!({"type":"conic","angle":-90,"center":[0.5,1],"stops":[[0,"#1d4ed8"],[0.5,"#93c5fd"],[0.5,"#0000"],[1,"#0000"]]}),
        json!({"type":"diamond","stops":two}),
        json!({"type":"diamond","center":[0.3,0.35],"radius":[80,50],"angle":25,"stops":two}),
        json!({"type":"diamond","stops":fade}),
        json!({"type":"conic","stops":fade}),
        image(json!({})),
        image(json!({"fit":"contain"})),
        image(json!({"fit":"fit","crop":{"x":0.25,"y":0.25,"width":0.5,"height":0.5}})),
        image(json!({"fit":"tile","scale":0.77})),
    ];
    let icons = [
        json!({"type":"conic","stops":palette}),
        json!({"type":"diamond","stops":two}),
        image(json!({"fit":"tile","scale":0.77})),
        image(json!({})),
    ];
    let mut nodes = vec![node(
        "f",
        None,
        "frame",
        [0.0, 0.0, 640.0, 640.0],
        json!({"fill":"#ffffff"}),
    )];
    for (i, fill) in fills.into_iter().enumerate() {
        let at = [
            16.0 + 156.0 * (i % 4) as f64,
            16.0 + 156.0 * (i / 4) as f64,
            140.0,
            140.0,
        ];
        let mut look = over(fill);
        look["radius"] = json!([20, 20, 4, 20]);
        nodes.push(node(&i.to_string(), Some("f"), "rectangle", at, look));
    }
    for (i, fill) in icons.into_iter().enumerate() {
        let mut icon = icon(fill);
        icon["id"] = json!(format!("icon{i}"));
        icon["parentId"] = json!("f");
        icon["bounds"] = json!({"x":16 + 156 * i,"y":484,"width":140,"height":140});
        nodes.push(icon);
    }
    let mut sheet = drawn(nodes);
    sheet.scale = 2.0;
    let size = (1280, 1280);
    both("paints", &sheet, size, PARITY);
    assert!(gpu(&sheet, size).is_none_or(|shown| shown.at(100, 100)[3] == 255));
}
