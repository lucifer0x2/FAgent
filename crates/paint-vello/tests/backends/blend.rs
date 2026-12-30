//! `blendMode` of layers, paints and shadows, lists of fills and `showBehind`.
use crate::blur::{shown, Shown};
use crate::css_blending::{blend, bytes, straight, MODES};
use crate::support::{both, cpu, node, Pixels, PARITY};
use fagent_paint_vello::EncodeOptions;
use serde_json::{json, Value};

const GROUND: [&str; 6] = [
    "#ff5a36",
    "#1f8f6b",
    "#28304a",
    "#f4e9c8",
    "#3d6bd980",
    "#c02a7f33",
];
const INKS: [&str; 7] = [
    "#ffcc00",
    "#2f49d1",
    "#808080",
    "#d94f8a",
    "#38c5b0b3",
    "#e8e2ff66",
    "#1a1c2240",
];
const CELL: f64 = 10.0;

/// Fails where pixel `at` is further than `most` from what the formula says.
#[track_caller]
fn near(what: &str, drawn: [u8; 4], expected: [f64; 4], most: f64) {
    let off = (0..4).map(|k| (f64::from(drawn[k]) - expected[k]).abs());
    let off = off.fold(0.0, f64::max);
    assert!(off <= most, "{what}: {drawn:?}, not {expected:.1?}");
}

/// Every color over every other, in a frame without a fill: some of the backdrops let through that there
/// is nothing behind them.
fn swatches(mode: Option<&str>, over: bool) -> Vec<Value> {
    let place = |b: usize, s: usize| [CELL * s as f64, CELL * b as f64, CELL, CELL];
    let size = [
        0.0,
        0.0,
        CELL * INKS.len() as f64,
        CELL * GROUND.len() as f64,
    ];
    let mut nodes = vec![node("frame", None, "frame", size, json!({}))];
    for (b, ground) in GROUND.iter().enumerate() {
        for (s, ink) in INKS.iter().enumerate() {
            let id = |kind: &str| format!("{kind}-{b}-{s}");
            let mut add = |id: String, look: Value| {
                nodes.push(node(&id, Some("frame"), "rectangle", place(b, s), look));
            };
            if mode.is_some() || !over {
                add(id("ground"), json!({"fill":ground}));
            }
            // Some are faint by their opacity.
            let opacity = if s % 2 == 0 { 1.0 } else { 0.6 };
            let ink = json!({"fill":ink,"opacity":opacity,"blendMode":mode.unwrap_or("normal")});
            if mode.is_some() || over {
                add(id("ink"), ink);
            }
        }
    }
    nodes
}

#[test]
fn every_mode_is_the_one_of_css() {
    let size = (70, 60);
    let draw = |nodes: Vec<Value>| cpu(&shown(nodes, 1.0), size);
    // What the backends round before they blend is no part of the question.
    let (ground, ink) = (draw(swatches(None, false)), draw(swatches(None, true)));
    for mode in MODES {
        let picture = shown(swatches(Some(mode), true), 1.0);
        let drawn = both(&format!("mode-{mode}"), &picture, size, 0.0);
        for (b, s) in (0..GROUND.len()).flat_map(|b| (0..INKS.len()).map(move |s| (b, s))) {
            let (x, y) = (10 * s as u32 + 5, 10 * b as u32 + 5);
            let expected = blend(mode, straight(ground.at(x, y)), straight(ink.at(x, y)));
            let what = format!("{mode}: {} over {}", INKS[s], GROUND[b]);
            near(&what, drawn.at(x, y), bytes(expected), 4.0);
        }
    }
}

const SIZE: (u16, u16) = (160, 120);

fn frame(look: Value) -> Value {
    node("frame", None, "frame", [0.0, 0.0, 160.0, 120.0], look)
}

/// Something with many colors: fields of a gradient, one of them faint.
fn photo(parent: &str) -> Vec<Value> {
    let fade = json!({"type":"linear","angle":115,
        "stops":[[0,"#ffd36b"],[0.45,"#e0567a"],[1,"#1d3f8f"]]});
    let place = [6.0, 6.0, 120.0, 100.0];
    let field = json!({"fill":"#2fbf9b80"});
    vec![
        node(
            "photo",
            Some(parent),
            "rectangle",
            place,
            json!({"fill":fade}),
        ),
        node(
            "field",
            Some(parent),
            "rectangle",
            [60.0, 40.0, 90.0, 40.0],
            field,
        ),
    ]
}

fn ink(parent: &str, bounds: [f64; 4], mode: &str) -> Value {
    let look = json!({"fill":"#f0a030d9","radius":9,"blendMode":mode});
    node("ink", Some(parent), "rectangle", bounds, look)
}

/// `nodes`, and what is missing in them to be a frame of their own.
fn at(nodes: &[Value], zoom: f64, direct: bool) -> Shown {
    let picture = shown(nodes.to_vec(), zoom);
    let options = EncodeOptions {
        direct,
        ..picture.options
    };
    Shown { options, ..picture }
}

/// Every pixel of `drawn` against `mode` putting `ink` on `ground`: pictures of what is put there, alone, and
/// of what is there without it.
#[track_caller]
fn put_by(mode: &str, ground: &Pixels, ink: &Pixels, drawn: &Pixels, most: f64) {
    for (x, y) in (0..drawn.height).flat_map(|y| (0..drawn.width).map(move |x| (x, y))) {
        let expected = blend(mode, straight(ground.at(x, y)), straight(ink.at(x, y)));
        near(
            &format!("{mode} at {x}, {y}"),
            drawn.at(x, y),
            bytes(expected),
            most,
        );
    }
}

/// Frames clip by default and mostly have no fill: what blends in them has to see through all of them.
#[test]
fn what_blends_meets_what_is_behind_frames_that_only_clip() {
    let clip = |id: &str, parent: &str, bounds: [f64; 4], radius: f64| {
        let look = json!({"clip":true,"radius":radius});
        node(id, Some(parent), "frame", bounds, look)
    };
    let frames = [
        clip("outer", "frame", [20.3, 14.6, 100.0, 84.0], 22.0),
        clip("inner", "outer", [30.0, 4.0, 110.0, 70.4], 0.0),
    ];
    let place = [10.0, 24.0, 98.0, 70.0];
    for (zoom, direct) in [(1.0, false), (1.0, true), (1.5, false), (1.5, true)] {
        let size = ((160.0 * zoom) as u16, (120.0 * zoom) as u16);
        let draw = |nodes: &[Value]| cpu(&at(nodes, zoom, direct), size);
        let mut below = vec![frame(json!({}))];
        below.extend(photo("frame"));
        below.extend(frames.clone());
        let mut alone = vec![frame(json!({}))];
        alone.extend(frames.clone());
        alone.push(ink("inner", place, "normal"));
        let (ground, only) = (draw(&below), draw(&alone));
        for mode in ["multiply", "difference", "plus-lighter", "luminosity"] {
            let mut all = below.clone();
            all.push(ink("inner", place, mode));
            let name = format!("nested-{mode}-{zoom}-{direct}");
            let drawn = both(&name, &at(&all, zoom, direct), size, PARITY);
            put_by(mode, &ground, &only, &drawn, 5.0);
            // It does something, and only in both frames.
            assert!(ground.apart(&drawn).beyond > 1500, "{mode}");
        }
    }
}

/// `over`, a picture with alpha, at `opacity` over `under`.
fn over(over: &Pixels, opacity: f64, under: &Pixels) -> Vec<[f64; 4]> {
    let pixels = over.rgba.as_chunks::<4>().0.iter();
    let pixels = pixels.zip(under.rgba.as_chunks::<4>().0);
    let put = |(over, under): (&[u8; 4], &[u8; 4])| {
        let through = 1.0 - f64::from(over[3]) / 255.0 * opacity;
        std::array::from_fn(|k| f64::from(over[k]) * opacity + f64::from(under[k]) * through)
    };
    pixels.map(put).collect()
}

#[track_caller]
fn all_near(what: &str, drawn: &Pixels, expected: &[[f64; 4]], most: f64) {
    for (i, (drawn, expected)) in drawn
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected)
        .enumerate()
    {
        let (x, y) = (i as u32 % 160, i as u32 / 160);
        near(&format!("{what} at {x}, {y}"), *drawn, *expected, most);
    }
}

/// The sheet of a board and the frame next to it are roots of their own.
#[test]
fn nothing_beyond_the_root_frame_shows_in_it() {
    let sheet = json!({"fill":"#b8c4d0"});
    let sheet = node("sheet", None, "rectangle", [0.0, 0.0, 160.0, 120.0], sheet);
    let look = json!({"fill":"#e03a5a"});
    let neighbor = node("neighbor", None, "frame", [90.0, 0.0, 70.0, 120.0], look);
    // Without a fill, with one that lets through, with one that hides, and without a clip.
    for (k, look) in [
        json!({"clip":true}),
        json!({"clip":true,"fill":"#ffffff80","radius":20}),
        json!({"clip":true,"fill":"#ffffff","radius":20}),
        json!({"fill":"#ffffff"}),
    ]
    .into_iter()
    .enumerate()
    {
        for direct in [false, true] {
            let mut look = look.clone();
            if direct {
                // A mode of the frame itself has nothing to work on.
                look["blendMode"] = json!("difference");
            }
            let mut own = vec![frame(look)];
            own.extend(photo("frame"));
            own.push(ink("frame", [30.0, 10.0, 125.0, 90.0], "color-burn"));
            let alone = cpu(&at(&own, 1.0, direct), SIZE);
            let mut board = vec![sheet.clone(), neighbor.clone()];
            let empty = cpu(&at(&board, 1.0, direct), SIZE);
            board.extend(own);
            let name = format!("board-{k}-{direct}");
            let drawn = both(&name, &at(&board, 1.0, direct), SIZE, PARITY);
            all_near(&name, &drawn, &over(&alone, 1.0, &empty), 2.0);
        }
    }
}

#[test]
fn a_group_is_what_its_layers_blend_in() {
    let group = |look: Value| {
        node(
            "group",
            Some("frame"),
            "frame",
            [0.0, 0.0, 160.0, 120.0],
            look,
        )
    };
    let place = [30.0, 30.0, 100.0, 60.0];
    let ground = |fill: &str| vec![frame(json!({"clip":true,"fill":fill}))];
    let inside = |parent: &str| {
        let mut inside = photo(parent);
        inside.push(ink(parent, place, "multiply"));
        inside
    };
    // In a frame of its own there is nothing else.
    let mut alone = vec![frame(json!({}))];
    alone.extend(inside("frame"));
    let alone = cpu(&at(&alone, 1.0, false), SIZE);
    for (fill, direct) in [("#3aa0ff", false), ("#3aa0ff", true), ("#3aa0ff30", false)] {
        let mut faded = ground(fill);
        faded.push(group(json!({"opacity":0.5})));
        faded.extend(inside("group"));
        let name = format!("faded-{fill}-{direct}");
        let drawn = both(&name, &at(&faded, 1.0, direct), SIZE, PARITY);
        let empty = cpu(&at(&ground(fill), 1.0, direct), SIZE);
        all_near(&name, &drawn, &over(&alone, 0.5, &empty), 2.0);

        // A group that blends is one picture, and what blends in it does not see further.
        for opacity in [1.0, 0.7] {
            let mut mixed = ground(fill);
            mixed.push(group(json!({"opacity":opacity,"blendMode":"screen"})));
            mixed.extend(inside("group"));
            let name = format!("mixed-{fill}-{direct}-{opacity}");
            let drawn = both(&name, &at(&mixed, 1.0, direct), SIZE, PARITY);
            let mut faint = alone.copy();
            for v in &mut faint.rgba {
                *v = (f64::from(*v) * opacity).round() as u8;
            }
            put_by("screen", &empty, &faint, &drawn, 4.0);
        }
    }
}

/// Two flat colors: what one becomes over the other is a color as well.
const LOW: &str = "#f0b43c";
const HIGH: &str = "#7ac8f0";

fn multiplied() -> String {
    let [low, high] = [[240.0, 180.0, 60.0], [122.0, 200.0, 240.0]];
    let of: [u8; 3] = std::array::from_fn(|k| (low[k] * high[k] / 255.0_f64).round() as u8);
    format!("#{:02x}{:02x}{:02x}", of[0], of[1], of[2])
}

/// The pictures of effects are made from what is drawn: with a blended node in them they are as if it had
/// its color.
#[test]
fn blurs_and_bars_see_what_blending_makes() {
    let place = [40.0, 20.0, 90.0, 80.0];
    let pair = |parent: &str, blended: bool| {
        let low = json!({"fill":LOW});
        let high = match blended {
            true => json!({"fill":HIGH,"blendMode":"multiply"}),
            false => json!({"fill":multiplied()}),
        };
        let low = node(
            "low",
            Some(parent),
            "rectangle",
            [10.0, 10.0, 140.0, 100.0],
            low,
        );
        // In a frame that clips, which is no group.
        let clips = json!({"clip":true});
        let clips = node(
            "clips",
            Some(parent),
            "frame",
            [0.0, 0.0, 120.0, 120.0],
            clips,
        );
        let high = node("high", Some("clips"), "rectangle", place, high);
        vec![low, clips, high]
    };
    let blurred = |blended: bool| {
        let effects = json!([{"type":"blur","radius":5}]);
        let look = json!({"effects":effects});
        let group = node(
            "group",
            Some("frame"),
            "frame",
            [0.0, 0.0, 160.0, 120.0],
            look,
        );
        let mut all = vec![frame(json!({"clip":true,"fill":"#ffffff"})), group];
        all.extend(pair("group", blended));
        all
    };
    let barred = |blended: bool| {
        let effects = json!([{"type":"backdrop-blur","radius":7}]);
        let look = json!({"fill":"#ffffff40","radius":12,"effects":effects});
        let mut all = vec![frame(json!({"clip":true,"fill":"#ffffff"}))];
        all.extend(pair("frame", blended));
        all.push(node(
            "bar",
            Some("frame"),
            "frame",
            [20.0, 40.0, 120.0, 50.0],
            look,
        ));
        all
    };
    for (name, nodes) in [
        ("in-a-blur", &blurred as &dyn Fn(bool) -> Vec<Value>),
        ("under-a-bar", &barred),
    ] {
        for direct in [false, true] {
            let drawn = both(name, &at(&nodes(true), 1.0, direct), SIZE, PARITY);
            let colored = cpu(&at(&nodes(false), 1.0, direct), SIZE);
            let apart = drawn.apart(&colored);
            assert!(apart.most <= 3, "{name}, {direct}: {apart:?}");
        }
    }
    // Over a bar it meets what that shows.
    let mut over_bar = barred(true);
    let ground = cpu(&at(&over_bar, 1.0, false), SIZE);
    over_bar.push(ink("frame", [50.0, 30.0, 70.0, 80.0], "difference"));
    let only = vec![
        frame(json!({})),
        ink("frame", [50.0, 30.0, 70.0, 80.0], "normal"),
    ];
    let only = cpu(&at(&only, 1.0, false), SIZE);
    let drawn = both("over-a-bar", &at(&over_bar, 1.0, false), SIZE, PARITY);
    put_by("difference", &ground, &only, &drawn, 4.0);

    // A layer that is blurred is put there by its mode, blurred, and at its opacity.
    let glow = |mode: &str| {
        let look = json!({"fill":"#ffb020","radius":20,"opacity":0.8,"blendMode":mode,
            "effects":[{"type":"blur","radius":6}]});
        node(
            "glow",
            Some("frame"),
            "rectangle",
            [40.0, 30.0, 70.0, 60.0],
            look,
        )
    };
    let only = cpu(&at(&[frame(json!({})), glow("normal")], 1.0, false), SIZE);
    for direct in [false, true] {
        let mut nodes = barred(true);
        let ground = cpu(&at(&nodes, 1.0, direct), SIZE);
        nodes.push(glow("screen"));
        let drawn = both("glow", &at(&nodes, 1.0, direct), SIZE, PARITY);
        put_by("screen", &ground, &only, &drawn, 4.0);
    }
}

/// Fills of one box are boxes on one another, whether the lowest hides what is behind them or not.
#[test]
fn a_list_of_fills_is_boxes_on_one_another() {
    let fade = json!({"type":"radial","center":[0.3,0.4],"stops":[[0,"#ffffff"],[1,"#20304000"]]});
    let hard = json!({"type":"diamond","stops":[[0,"#ff8000"],[1,"#3060ff"]]});
    let place = [20.0, 20.0, 120.0, 80.0];
    for (k, bottom) in ["#e8c070", "#e8c07060"].into_iter().enumerate() {
        let fills = [
            (json!(bottom), "normal"),
            (fade.clone(), "multiply"),
            (json!("#50d0a0c0"), "normal"),
            (hard.clone(), "soft-light"),
        ];
        let base = || {
            let mut base = vec![frame(json!({"clip":true}))];
            base.extend(photo("frame"));
            base
        };
        let mut one = base();
        let extra = fills[1..].iter().map(|(paint, mode)| {
            let mut paint = match paint.is_string() {
                true => json!({"type":"solid","color":paint}),
                false => paint.clone(),
            };
            paint["blendMode"] = json!(mode);
            paint
        });
        let look = json!({"fill":bottom,"extraFills":extra.collect::<Vec<_>>()});
        one.push(node("one", Some("frame"), "rectangle", place, look));
        let mut many = base();
        for (i, (paint, mode)) in fills.iter().enumerate() {
            let look = json!({"fill":paint,"blendMode":mode});
            many.push(node(
                &format!("m{i}"),
                Some("frame"),
                "rectangle",
                place,
                look,
            ));
        }
        for direct in [false, true] {
            let name = format!("fills-{k}-{direct}");
            let one = both(&name, &at(&one, 1.0, direct), SIZE, PARITY);
            let many = cpu(&at(&many, 1.0, direct), SIZE);
            let apart = one.apart(&many);
            assert!(apart.most <= 2, "{name}: {apart:?}");
        }
        // The same paints on a path as large as the box.
        let mut path = base();
        let vector = json!({"viewBox":[0,0,120,80],"parts":[{"d":"M0 0h120v80H0z"}],
            "fill":bottom,"extraFills":one[3]["extraFills"]});
        path.push(node(
            "path",
            Some("frame"),
            "vector",
            place,
            json!({"vector":vector}),
        ));
        let name = format!("fills-path-{k}");
        let path = both(&name, &at(&path, 1.0, false), SIZE, PARITY);
        let apart = path.apart(&cpu(&at(&one, 1.0, false), SIZE));
        assert!(apart.most <= 2, "{name}: {apart:?}");
    }
}

/// How blurred shadows can be drawn: by the filter, by Vello's formula, and by a plan's.
fn ways() -> [(&'static str, EncodeOptions); 3] {
    use fagent_paint_vello::Shadows;
    let options = EncodeOptions::default();
    let analytic = EncodeOptions {
        shadows: Shadows::Analytic,
        ..options
    };
    let direct = EncodeOptions {
        direct: true,
        ..options
    };
    [
        ("filter", options),
        ("formula", analytic),
        ("direct", direct),
    ]
}

#[test]
fn shadows_blend_with_what_is_behind_the_box() {
    let place = [40.0, 30.0, 80.0, 50.0];
    let card = |fill: &str, mode: Option<&str>, inset: bool| {
        let shadow = |blur: f64, y: f64, color: &str| {
            json!({"y":y,"blur":blur,"color":color,"inset":inset,
                "blendMode":mode.unwrap_or("normal")})
        };
        let shadows = json!([
            shadow(12.0, 6.0, "#d0208060"),
            shadow(0.0, 14.0, "#2080d0a0")
        ]);
        let look = json!({"fill":fill,"radius":10,"shadow":shadows});
        node("card", Some("frame"), "frame", place, look)
    };
    for (way, options) in ways() {
        let draw = |nodes: Vec<Value>| {
            let picture = Shown {
                options,
                ..shown(nodes, 1.0)
            };
            cpu(&picture, SIZE)
        };
        let base = |more: Option<Value>| {
            let mut base = vec![frame(json!({"clip":true}))];
            base.extend(photo("frame"));
            base.extend(more);
            base
        };
        for inset in [false, true] {
            // One at a time: the lower one is a part of what the upper one meets.
            let one = |of: usize, mode: Option<&str>| {
                let mut card = card("transparent", mode, inset);
                card["shadow"] = json!([card["shadow"][of]]);
                card
            };
            for (of, mode) in [(0, "multiply"), (1, "screen"), (0, "plus-lighter")] {
                let ground = draw(base(None));
                let only = draw(vec![frame(json!({})), one(of, None)]);
                let name = format!("shadow-{way}-{inset}-{mode}");
                let picture = Shown {
                    options,
                    ..shown(base(Some(one(of, Some(mode)))), 1.0)
                };
                let drawn = both(&name, &picture, SIZE, PARITY);
                put_by(mode, &ground, &only, &drawn, 4.0);
                assert!(ground.apart(&drawn).beyond > 200, "{name}");
            }
        }
    }
}

/// CSS cuts an outer shadow under its box; `showBehind` goes on there.
#[test]
fn a_shadow_shows_behind_a_box_that_lets_it() {
    let place = [30.0, 25.0, 100.0, 60.0];
    let card = |fill: &str, more: Value| {
        let mut shadow = json!({"y":4,"blur":10,"color":"#102040c0"});
        shadow
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let look = json!({"fill":fill,"radius":12,"shadow":[shadow]});
        node("card", Some("frame"), "frame", place, look)
    };
    for (way, options) in ways() {
        let draw = |name: &str, card: Value| {
            let picture = Shown {
                options,
                ..shown(vec![frame(json!({"fill":"#ffe0a0"})), card], 1.0)
            };
            both(&format!("behind-{way}-{name}"), &picture, SIZE, PARITY)
        };
        let cut = draw("cut", card("#40a0ff66", json!({})));
        let shown = draw("shown", card("#40a0ff66", json!({"showBehind":true})));
        // In the middle the shadow has its whole color.
        let sand = [255.0, 224.0, 160.0, 255.0].map(|v| v / 255.0);
        let shadow = [16.0, 32.0, 64.0, 192.0].map(|v| v / 255.0);
        let glass = [64.0, 160.0, 255.0, 102.0].map(|v| v / 255.0);
        let below = blend("normal", sand, shadow);
        near(
            way,
            shown.at(80, 55),
            bytes(blend("normal", below, glass)),
            2.0,
        );
        near(
            way,
            cut.at(80, 55),
            bytes(blend("normal", sand, glass)),
            2.0,
        );
        // Beside the box it is the same, and an opaque one hides it.
        for (x, y) in [(80, 90), (24, 60), (134, 50), (80, 20)] {
            assert_eq!(cut.at(x, y), shown.at(x, y), "{way}: {x}, {y}");
        }
        let [plain, behind] = [json!({}), json!({"showBehind":true})]
            .map(|more| draw("opaque", card("#40a0ff", more)));
        assert_eq!(plain.apart(&behind).most, 0, "{way}");
    }
}

/// What is behind a bar or a pane covers what its own shadow has there, whatever its frame lets through.
#[test]
fn no_shadow_shows_behind_a_box_that_shows_its_backdrop() {
    for effect in [
        json!({"type":"backdrop-blur","radius":4}),
        json!({"type":"glass"}),
    ] {
        for ground in ["#ffe0a0", "#00000000"] {
            let draw = |behind: bool| {
                let look = json!({"fill":"#ffffff22","radius":12,"effects":[effect],
                    "shadow":[{"x":6,"y":6,"blur":6,"color":"#000000","showBehind":behind}]});
                let bar = node(
                    "bar",
                    Some("frame"),
                    "frame",
                    [30.0, 25.0, 100.0, 60.0],
                    look,
                );
                let picture = shown(vec![frame(json!({"fill":ground})), bar], 1.0);
                both(&format!("bar-shadow-{behind}"), &picture, SIZE, PARITY)
            };
            assert_eq!(
                draw(true).apart(&draw(false)).most,
                0,
                "{effect} on {ground}"
            );
        }
    }
}

/// An opacity of an image fill, which has no color to put it into.
#[test]
fn an_image_fades_as_a_fill() {
    let place = [10.0, 10.0, 128.0, 96.0];
    let image = |opacity: f64| {
        let fill = json!({"type":"image","assetId":crate::blur::SKY,"fit":"fit","opacity":opacity});
        let look = json!({"fill":"#ffffff","extraFills":[fill]});
        shown(vec![node("a", None, "rectangle", place, look)], 1.0)
    };
    let whole = cpu(&image(1.0), SIZE);
    let drawn = both("image-faded", &image(0.25), SIZE, PARITY);
    for (x, y) in [(20, 20), (60, 50), (110, 90)] {
        let expected = whole.at(x, y).map(|v| 255.0 * 0.75 + f64::from(v) * 0.25);
        near("faded", drawn.at(x, y), expected, 1.5);
    }
}

/// A group that blends is cut as one picture: what its lower parts are does not show along the edge.
#[test]
fn a_blended_group_is_cut_as_one() {
    let place = [20.4, 15.3, 100.0, 80.0];
    let nodes = |mode: Option<&str>| {
        let mut nodes = vec![frame(json!({}))];
        nodes.extend(photo("frame"));
        if mode.is_none() {
            nodes.truncate(1);
        }
        nodes.push(node(
            "open",
            Some("frame"),
            "frame",
            place,
            json!({"clip":true,"radius":30}),
        ));
        let look = json!({"fill":"#ffffff","blendMode":mode.unwrap_or("normal")});
        let dark = json!({"fill":"#204060"});
        nodes.push(node("group", Some("open"), "frame", place, look));
        nodes.push(node("dark", Some("group"), "rectangle", place, dark));
        nodes
    };
    let mut ground = nodes(Some("normal"));
    ground.truncate(3);
    let ground = cpu(&at(&ground, 1.0, false), SIZE);
    // Alone the frame clips with a layer.
    let only = cpu(&at(&nodes(None), 1.0, false), SIZE);
    for direct in [false, true] {
        let name = format!("group-cut-{direct}");
        let drawn = both(
            &name,
            &at(&nodes(Some("screen")), 1.0, direct),
            SIZE,
            PARITY,
        );
        put_by("screen", &ground, &only, &drawn, 4.0);
    }
}

/// A backdrop is what the group of a node painted before it, and one with a mode is a group.
#[test]
fn a_bar_in_a_blended_layer_sees_only_that() {
    let inside = |parent: &str| {
        let bar = json!({"fill":"#ffffff40","effects":[{"type":"backdrop-blur","radius":6}]});
        let low = json!({"fill":"#e03a5a"});
        vec![
            node(
                "low",
                Some(parent),
                "rectangle",
                [40.0, 20.0, 40.0, 80.0],
                low,
            ),
            node("bar", Some(parent), "frame", [20.0, 40.0, 120.0, 40.0], bar),
        ]
    };
    let mut ground = vec![frame(json!({}))];
    ground.extend(photo("frame"));
    let mut all = ground.clone();
    all.push(node(
        "layer",
        Some("frame"),
        "frame",
        [0.0, 0.0, 160.0, 120.0],
        json!({"blendMode":"multiply"}),
    ));
    all.extend(inside("layer"));
    let mut alone = vec![frame(json!({}))];
    alone.extend(inside("frame"));
    let ground = cpu(&at(&ground, 1.0, false), SIZE);
    let alone = cpu(&at(&alone, 1.0, false), SIZE);
    let drawn = both("bar-in-a-layer", &at(&all, 1.0, false), SIZE, PARITY);
    put_by("multiply", &ground, &alone, &drawn, 4.0);
}

/// The shadow meets what is behind the text, which has no fill to be seen.
fn shadowed_text(mode: &str) -> Value {
    let mut text = crate::blur::text("text", "frame", [20.0, 30.0], "Glow", 40.0);
    text["fill"] = json!("transparent");
    text["textShadow"] = json!([{"x":3,"y":4,"blur":2,"spread":0,"inset":false,"color":"#38c5b0",
            "blendMode":mode}]);
    text
}

/// That of a vector as well, which lies beside the picture, or it would be in the way.
fn shadowed_vector(mode: &str) -> Value {
    let shadow = json!([{"x":90,"y":4,"blur":3,"color":"#38c5b0","blendMode":mode}]);
    let own = json!({"viewBox":[0,0,24,24],"parts":[{"d":"M4 12h16"}],"shadow":shadow,
        "stroke":{"color":"#00000040","width":6,"dash":[3,7],"cap":"round","join":"round"}});
    let place = [-70.0, 20.0, 60.0, 60.0];
    node(
        "icon",
        Some("frame"),
        "vector",
        place,
        json!({"vector":own}),
    )
}

/// A box whose shadows show behind it, and a path with its shape, are one thing, whatever cuts them.
#[test]
fn shadows_of_a_vector_blend_as_those_of_a_box() {
    let shadow = json!([
        {"x":6,"y":8,"blur":6,"spread":0,"inset":false,"color":"#38c5b0","blendMode":"multiply"},
        {"x":-14,"y":5,"blur":3,"spread":0,"inset":false,"color":"#ff2d5580"},
        {"x":2,"y":-9,"blur":0,"spread":0,"inset":false,"color":"#ffd36b","blendMode":"difference"}]);
    let place = [50.0, 40.0, 50.0, 40.0];
    let mut boxed = json!({"fill":"#f0a030a0","shadow":shadow});
    for layer in boxed["shadow"].as_array_mut().unwrap() {
        layer["showBehind"] = json!(true);
    }
    let own = json!({"viewBox":[0,0,50,40],"parts":[{"d":"M0 0h50v40H0z"}],"fill":"#f0a030a0",
        "shadow":shadow});
    let own = json!({ "vector": own });
    let within = json!({"clip":true,"radius":14});
    let faint = json!({"clip":true,"radius":14,"opacity":0.7,"fill":"#ffffff60"});
    for (name, around) in [("open", within), ("group", faint)] {
        let nodes = |kind: &str, look: &Value| {
            let mut nodes = vec![frame(json!({}))];
            nodes.extend(photo("frame"));
            let bounds = [34.0, 24.0, 90.0, 66.0];
            nodes.push(node("clip", Some("frame"), "frame", bounds, around.clone()));
            nodes.push(node("it", Some("clip"), kind, place, look.clone()));
            nodes
        };
        let expected = cpu(&at(&nodes("rectangle", &boxed), 1.0, false), SIZE);
        for direct in [false, true] {
            let picture = at(&nodes("vector", &own), 1.0, direct);
            let drawn = both(&format!("vector-{name}-{direct}"), &picture, SIZE, PARITY);
            let apart = drawn.apart(&expected);
            assert!(apart.most <= 6, "{name} {direct}: {apart:?}");
        }
    }
}

#[test]
fn a_shadow_of_a_text_or_a_vector_blends() {
    for (kind, of) in [
        ("text", shadowed_text as fn(&str) -> Value),
        ("vector", shadowed_vector),
    ] {
        let nodes = |mode: &str| {
            let mut nodes = vec![frame(json!({}))];
            nodes.extend(photo("frame"));
            nodes.push(of(mode));
            nodes
        };
        let mut ground = nodes("normal");
        ground.pop();
        let mut only = nodes("normal");
        only.drain(1..only.len() - 1);
        let [ground, only] = [ground, only].map(|nodes| cpu(&at(&nodes, 1.0, false), SIZE));
        for direct in [false, true] {
            let name = format!("{kind}-shadow-{direct}");
            let drawn = both(&name, &at(&nodes("multiply"), 1.0, direct), SIZE, PARITY);
            put_by("multiply", &ground, &only, &drawn, 4.0);
        }
        let plain = cpu(&at(&nodes("normal"), 1.0, false), SIZE);
        let blended = cpu(&at(&nodes("multiply"), 1.0, false), SIZE);
        assert!(plain.apart(&blended).beyond > 200);
    }
}

/// Every mode over colors and over white, lists of fills, shadows and frames that clip, to look at.
fn sheet() -> Vec<Value> {
    const CELL: [f64; 2] = [84.0, 62.0];
    let [across, down] = [96.0, 88.0];
    let sky = json!({"type":"linear","angle":120,
        "stops":[[0,"#ffd36b"],[0.45,"#e0567a"],[1,"#1d3f8f"]]});
    let dusk = json!({"type":"linear","angle":90,"stops":[[0,"#35c2a0"],[1,"#f4e9c8"]]});
    let look = json!({"clip":true,"fill":"#eef1f6"});
    let mut nodes = vec![node("frame", None, "frame", [0.0, 0.0, 876.0, 448.0], look)];
    // A cell clips and has no fill, but for its ground.
    let mut cell = |at: usize, name: &str, ground: &Value, kind: &str, look: Value| {
        let (x, y) = (
            12.0 + across * (at % 9) as f64,
            10.0 + down * (at / 9) as f64,
        );
        let id = format!("cell{at}");
        let box_ = json!({"clip":true,"radius":8});
        let ink = [x + 16.0, y + 11.0, 52.0, 40.0];
        nodes.extend([
            node(&id, Some("frame"), "frame", [x, y, CELL[0], CELL[1]], box_),
            node(
                &format!("g{at}"),
                Some(&id),
                "rectangle",
                [x, y, CELL[0], CELL[1]],
                json!({"fill":ground}),
            ),
            node(&format!("ink{at}"), Some(&id), kind, ink, look),
            crate::blur::text(&format!("t{at}"), "frame", [x, y + 63.0], name, 10.0),
        ]);
        (id, [x, y])
    };
    let white = json!("#ffffff");
    for (i, mode) in MODES.iter().enumerate() {
        let ink = json!({"fill":dusk,"radius":8,"blendMode":mode});
        cell(i, mode, &sky, "rectangle", ink.clone());
        cell(18 + i, mode, &white, "rectangle", ink);
    }
    let mode = |mode: &str, paint: &Value| {
        let mut paint = match paint.is_string() {
            true => json!({"type":"solid","color":paint}),
            false => paint.clone(),
        };
        paint["blendMode"] = json!(mode);
        paint
    };
    let list = json!([
        mode("multiply", &dusk),
        "#1d3f8f40",
        mode("hue", &json!("#ffcc00"))
    ]);
    let shadow = |more: Value| {
        let mut shadow = json!({"x":5,"y":7,"blur":8,"color":"#13182ae0"});
        shadow
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        json!({"fill":"#ffffff60","radius":8,"shadow":[shadow]})
    };
    for (i, (name, look)) in [
        (
            "fills on opaque",
            json!({"fill":"#f4e9c8","extraFills":list,"radius":8}),
        ),
        (
            "fills on glass",
            json!({"fill":"#f4e9c840","extraFills":list,"radius":8}),
        ),
        ("shadow", shadow(json!({}))),
        ("showBehind", shadow(json!({"showBehind":true}))),
        (
            "multiply shadow",
            shadow(json!({"color":"#35c2a0","blendMode":"multiply"})),
        ),
        (
            "burning inset",
            shadow(json!({"inset":true,"color":"#ff5a36","blendMode":"color-burn"})),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        cell(36 + i, name, &sky, "rectangle", look);
    }
    // Two frames that only clip, one in the other, around what blends.
    let clips = json!({"clip":true,"radius":16});
    let (_, [x, y]) = cell(42, "in two clips", &sky, "frame", clips.clone());
    let faded = json!({"opacity":0.6});
    let (_, [u, v]) = cell(43, "in a faded group", &sky, "frame", faded);
    let place = |dx: f64, dy: f64, w: f64, h: f64| [x + dx, y + dy, w, h];
    let other = |dx: f64, dy: f64, w: f64, h: f64| [u + dx, v + dy, w, h];
    let ink = json!({"fill":"#38c5b0","blendMode":"multiply"});
    nodes.extend([
        node(
            "white",
            Some("ink42"),
            "rectangle",
            place(16.0, 11.0, 26.0, 40.0),
            json!({"fill":"#ffffff"}),
        ),
        node(
            "inner",
            Some("ink42"),
            "frame",
            place(24.0, 16.0, 60.0, 30.0),
            json!({"clip":true}),
        ),
        node(
            "deep",
            Some("inner"),
            "rectangle",
            place(10.0, 20.0, 70.0, 20.0),
            ink,
        ),
        node(
            "low",
            Some("ink43"),
            "rectangle",
            other(16.0, 11.0, 36.0, 40.0),
            json!({"fill":"#ffcc00"}),
        ),
        node(
            "high",
            Some("ink43"),
            "rectangle",
            other(32.0, 19.0, 36.0, 24.0),
            json!({"fill":"#38c5b0","blendMode":"difference"}),
        ),
    ]);
    nodes
}

/// A sheet to look at, as both backends draw it; `web/tests` compare such cells with a browser.
#[test]
fn a_sheet_of_blends() {
    let nodes = sheet();
    if let Some(directory) = std::env::var_os("FAGENT_PICTURES") {
        let path = std::path::Path::new(&directory).join("sheet-blends.json");
        std::fs::write(path, json!(nodes).to_string()).unwrap();
    }
    both(
        "sheet-blends",
        &at(&nodes, 2.0, false),
        (1752, 1096),
        PARITY,
    );
}
