//! `rotate`, `flip` and `repeat` (Task 65, P8). Where something is seen is computed here, from the angle and the
//! middle of its box.
use crate::blur::{gaussian, shown, text, Shown, HOLES, SKY};
use crate::support::{both, cpu, node, Pixels, PARITY};
use fagent_paint_vello::EncodeOptions;
use serde_json::{json, Value};

const SIZE: (u16, u16) = (200, 160);

fn frame(look: Value) -> Value {
    let mut all = json!({"fill":"#ffffff","clip":true});
    let look = look.as_object().unwrap().clone();
    all.as_object_mut().unwrap().extend(look);
    node("frame", None, "frame", [0.0, 0.0, 200.0, 160.0], all)
}

fn boxed(id: &str, parent: &str, bounds: [f64; 4], look: Value) -> Value {
    node(id, Some(parent), "frame", bounds, look)
}

fn size(zoom: f64) -> (u16, u16) {
    let side = |side: u16| (f64::from(side) * zoom) as u16;
    (side(SIZE.0), side(SIZE.1))
}

/// Where the point `x`, `y` of the frame is in a box that was turned by `angle`, from its middle.
fn from_middle([x, y, w, h]: [f64; 4], angle: f64, at: [f64; 2]) -> [f64; 2] {
    let (dx, dy) = (at[0] - (x + w / 2.0), at[1] - (y + h / 2.0));
    let (sin, cos) = angle.to_radians().sin_cos();
    [dx * cos + dy * sin, dy * cos - dx * sin]
}

/// How far a point is inside a box that was turned by `angle`; less than 0 outside.
fn inside(bounds: [f64; 4], angle: f64, at: [f64; 2]) -> f64 {
    let [dx, dy] = from_middle(bounds, angle, at);
    (bounds[2] / 2.0 - dx.abs()).min(bounds[3] / 2.0 - dy.abs())
}

/// Checks the pixels of `drawn` for which `expected` has something to say, against what it says.
#[track_caller]
fn check(
    what: &str,
    drawn: &Pixels,
    zoom: f64,
    most: f64,
    expected: impl Fn([f64; 2], usize) -> Option<[f64; 4]>,
) {
    let (mut worst, mut count, mut place) = (0.0_f64, 0, (0, 0));
    for y in 0..drawn.height {
        for x in 0..drawn.width {
            let at = [f64::from(x) + 0.5, f64::from(y) + 0.5].map(|v| v / zoom);
            let Some(wanted) = expected(at, (y * drawn.width + x) as usize) else {
                continue;
            };
            count += 1;
            let here = drawn.at(x, y).map(f64::from);
            let off = (0..4).map(|k| (here[k] - wanted[k]).abs());
            let off = off.fold(0.0, f64::max);
            if off > worst {
                (worst, place) = (off, (x, y));
            }
        }
    }
    println!("{what}: {worst:.1} of 255 at most in {count} pixels");
    assert!(count > 500, "{what}: {count}");
    assert!(
        worst <= most,
        "{what}: {worst:.1} of 255 at {place:?}, {:?}",
        drawn.at(place.0, place.1)
    );
}

fn color(hex: &str) -> [f64; 4] {
    let part = |at: usize| f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap());
    [part(1), part(3), part(5), 255.0]
}

/// The box, its corner, and what is in it, for every kind of turn.
#[test]
fn a_box_turns_about_its_middle_with_all_that_is_in_it() {
    let place = [60.0, 50.0, 80.0, 40.0];
    let corner = [60.0, 50.0, 20.0, 10.0];
    for (i, (angle, flip)) in [
        (30.0, "none"),
        (90.0, "none"),
        (-45.0, "x"),
        (180.0, "y"),
        (12.5, "xy"),
    ]
    .into_iter()
    .enumerate()
    {
        let look = json!({"fill":"#2456d6","rotate":angle,"flip":flip});
        let nodes = vec![
            frame(json!({})),
            boxed("card", "frame", place, look),
            boxed("mark", "card", corner, json!({"fill":"#ffcc00"})),
        ];
        let [x, y] = match flip {
            "none" => [1.0, 1.0],
            "x" => [-1.0, 1.0],
            "y" => [1.0, -1.0],
            _ => [-1.0, -1.0],
        };
        for zoom in [1.0, 2.0] {
            let drawn = both(
                &format!("turn-{i}-{zoom}"),
                &shown(nodes.clone(), zoom),
                size(zoom),
                PARITY,
            );
            check(&format!("{angle}° {flip}"), &drawn, zoom, 1.0, |at, _| {
                // Pixels along an edge are of two colors.
                let edge = 1.0 / zoom;
                let deep = inside(place, angle, at);
                let [dx, dy] = from_middle(place, angle, at);
                // The mark is in the top left corner until it is mirrored.
                let (dx, dy) = (dx * x + 40.0, dy * y + 20.0);
                let marked = (20.0 - dx).min(10.0 - dy);
                match () {
                    () if deep < -edge => Some(color("#ffffff")),
                    () if deep.abs() <= edge || marked.abs() <= edge => None,
                    () if marked > 0.0 => Some(color("#ffcc00")),
                    () => Some(color("#2456d6")),
                }
            });
        }
    }
}

/// Turns in turns add up, and clips cut along the edges of the turned box.
#[test]
fn a_clip_and_a_turn_in_a_turn() {
    let outer = [50.0, 40.0, 100.0, 80.0];
    let look = json!({"fill":"#e8f0ff","rotate":20,"clip":true});
    let inner = [90.0, 70.0, 120.0, 20.0];
    let nodes = vec![
        frame(json!({})),
        boxed("a", "frame", outer, look),
        boxed("b", "a", inner, json!({"fill":"#d62456","rotate":25})),
    ];
    let drawn = both("turn-nested", &shown(nodes, 1.0), SIZE, PARITY);
    check("a turn in a turn", &drawn, 1.0, 1.0, |at, _| {
        let deep = inside(outer, 20.0, at);
        let [dx, dy] = from_middle(outer, 20.0, at);
        let bar = inside(inner, 25.0, [100.0 + dx, 80.0 + dy]);
        match () {
            () if deep.abs() <= 1.0 || deep > 0.0 && bar.abs() <= 1.0 => None,
            () if deep < 0.0 => Some(color("#ffffff")),
            () if bar > 0.0 => Some(color("#d62456")),
            () => Some(color("#e8f0ff")),
        }
    });
}

/// Something with edges, colors and letters behind a bar.
fn busy() -> Vec<Value> {
    let fade = json!({"type":"linear","angle":160,"stops":[[0,"#fff1c4"],[1,"#3d6bd9"]]});
    let mut nodes = vec![frame(json!({"fill":fade}))];
    for (i, color) in ["#ff2d55", "#34c759", "#5856d6"].iter().enumerate() {
        let y = 6.0 + 52.0 * i as f64;
        let look = json!({"fill":"#ffffff","radius":10,"rotate":4.0 * i as f64});
        let id = format!("card{i}");
        nodes.push(boxed(&id, "frame", [8.0, y, 184.0, 44.0], look));
        let look = json!({"fill":color,"radius":8});
        let dot = boxed(&format!("dot{i}"), &id, [16.0, y + 6.0, 30.0, 30.0], look);
        nodes.push(dot);
        let title = format!("title{i}");
        nodes.push(text(&title, &id, [58.0, y + 8.0], "Swim lane 4", 15.0));
    }
    let look = json!({"assetId":SKY,"fit":"cover","rotate":-15});
    let photo = [120.0, 80.0, 60.0, 50.0];
    nodes.push(node("photo", Some("frame"), "image", photo, look));
    nodes
}

/// A bar over the middle and one over an edge and a corner of the frame, beyond which what is behind them
/// is mirrored: in the frame, not along the sides of the bar.
#[test]
fn a_turned_bar_shows_what_is_behind_it_blurred() {
    let glass = [64.0; 4];
    for (i, (place, angle, radius)) in [
        ([40.0, 60.0, 120.0, 40.0], 30.0, 6.0),
        ([-30.0, 110.0, 120.0, 40.0], 60.0, 5.0),
        ([20.0, 40.0, 160.0, 80.0], 90.0, 10.0),
        ([130.0, 100.0, 90.0, 50.0], -40.0, 14.0),
    ]
    .into_iter()
    .enumerate()
    {
        for zoom in [1.0, 2.0] {
            let bare = cpu(&shown(busy(), zoom), size(zoom));
            let blurred = gaussian(&bare, radius, zoom, true, [0.0, 0.0, 200.0, 160.0]);
            let look = json!({"fill":"#ffffff40","rotate":angle,
                "effects":[{"type":"backdrop-blur","radius":radius}]});
            let mut nodes = busy();
            nodes.push(boxed("bar", "frame", place, look));
            // In a turned card it still shows what is behind that.
            let name = format!("turned-bar-{i}-{zoom}");
            let drawn = both(&name, &shown(nodes, zoom), size(zoom), PARITY);
            check(&name, &drawn, zoom, 8.0, |at, i| {
                let deep = inside(place, angle, at) * zoom;
                let bare = bare.rgba.as_chunks::<4>().0[i].map(f64::from);
                match () {
                    () if deep < -1.0 => Some(bare),
                    () if deep <= 1.0 => None,
                    () => {
                        let through = 1.0 - glass[3] / 255.0;
                        Some(std::array::from_fn(|k| glass[k] + blurred[i][k] * through))
                    }
                }
            });
        }
    }
}

/// A bar in a turned card shows the card and what is behind that too, wherever the turn is.
#[test]
fn a_bar_in_a_turned_card_shows_what_is_behind_the_card() {
    let glass = [64.0; 4];
    let card = [30.0, 30.0, 140.0, 100.0];
    let (tilt, more) = (25.0, -40.0);
    let bar = [60.0, 60.0, 80.0, 40.0];
    let mut nodes = busy();
    let look = json!({"fill":"#ffcc0060","rotate":tilt});
    nodes.push(boxed("holder", "frame", card, look));
    let bare = cpu(&shown(nodes.clone(), 1.0), SIZE);
    let look = json!({"fill":"#ffffff40","rotate":more,
        "effects":[{"type":"backdrop-blur","radius":7}]});
    nodes.push(boxed("bar", "holder", bar, look));
    let drawn = both("bar-in-turned", &shown(nodes, 1.0), SIZE, PARITY);
    let blurred = gaussian(&bare, 7.0, 1.0, true, [0.0, 0.0, 200.0, 160.0]);
    check("a bar in a turned card", &drawn, 1.0, 8.0, |at, i| {
        let [dx, dy] = from_middle(card, tilt, at);
        let deep = inside(bar, more, [100.0 + dx, 80.0 + dy]);
        let through = 1.0 - glass[3] / 255.0;
        (deep > 1.0).then(|| std::array::from_fn(|k| glass[k] + blurred[i][k] * through))
    });
}

/// The blur of something turned is that of its turned picture, shadows and all: a Gaussian has no
/// direction. At 90° nothing of it is between pixels.
/// A pane that was turned by a quarter, or mirrored, over a ground looks like the upright one over the ground
/// turned back: the places of the boxes are worked out here, and pixels only change places.
#[test]
fn glass_growing_blurs_and_paths_turn_with_their_box() {
    const SIDE: f64 = 160.0;
    let ground = [
        ([0.0, 0.0, 160.0, 70.0], "#1d3f8f"),
        ([0.0, 50.0, 60.0, 110.0], "#ffd36b"),
        ([50.0, 90.0, 110.0, 70.0], "#e0567a"),
        ([20.0, 20.0, 24.0, 90.0], "#ffffff"),
        ([80.0, 40.0, 50.0, 16.0], "#35c2a0"),
        ([96.0, 70.0, 14.0, 60.0], "#13182a"),
        ([120.0, 110.0, 30.0, 30.0], "#ffcc00"),
    ];
    // Where something is after the turn, and which pixel of the upright picture is seen at one of the other.
    type Way = (
        &'static str,
        Value,
        fn([f64; 4]) -> [f64; 4],
        fn(usize, usize, usize) -> [usize; 2],
    );
    let ways: [Way; 3] = [
        (
            "quarter",
            json!({"rotate":90}),
            |[x, y, w, h]| [SIDE - y - h, x, h, w],
            |x, y, last| [y, last - x],
        ),
        (
            "half",
            json!({"rotate":-180}),
            |[x, y, w, h]| [SIDE - x - w, SIDE - y - h, w, h],
            |x, y, last| [last - x, last - y],
        ),
        (
            "mirrored",
            json!({"flip":"x"}),
            |[x, y, w, h]| [SIDE - x - w, y, w, h],
            |x, y, last| [last - x, y],
        ),
    ];
    let effects = [
        ("glass", json!({"type":"glass"})),
        (
            "sharp",
            json!({"type":"glass","radius":0,"refraction":1,"depth":24,"splay":0.5}),
        ),
        (
            "growing",
            json!({"type":"backdrop-blur","radius":[10,0],"angle":90}),
        ),
        ("layer", json!({"type":"blur","radius":[0,8],"angle":180})),
        ("joined", json!(null)),
        ("taper", json!(null)),
        ("words", json!(null)),
    ];
    // What is no box: a joined shape in two paints, a stroke that runs out, and words on an arc.
    let drawn = |effect: &str, bounds: [f64; 4], look: Value| {
        let fade = json!({"type":"linear","angle":60,"stops":[[0,"#d62456"],[1,"#ffcc0080"]]});
        let vector = |vector: Value| {
            let look = look.as_object().unwrap().clone();
            let mut n = node(
                "pane",
                Some("frame"),
                "vector",
                bounds,
                json!({ "vector": vector }),
            );
            n.as_object_mut().unwrap().extend(look);
            n
        };
        match effect {
            "joined" => vector(
                json!({"viewBox":[0,0,24,16],"fill":fade,"shadow":[{"y":0,"blur":6,"color":"#000"}],
                "parts":[{"d":"M2 2h14v12h-14z"},{"d":"M8 5l12 2-9 8z","op":"exclude"},{"d":"M4 4h3v3h-3z","op":"subtract"}]}),
            ),
            "taper" => vector(
                json!({"viewBox":[0,0,24,16],"fill":"none","parts":[{"d":"M2 14C8 0 14 16 22 2"}],
                "stroke":{"color":fade,"width":4,"cap":"square","taper":[0,1]}}),
            ),
            _ => {
                let mut n =
                    crate::blur::text("pane", "frame", [bounds[0], bounds[1]], "Round it", 22.0);
                n["bounds"] =
                    json!({"x":bounds[0],"y":bounds[1],"width":bounds[2],"height":bounds[3]});
                n["textPath"] = json!({"path":"M0 60Q50 0 100 60","offset":4,
                    "bounds":{"x":0,"y":0,"width":100,"height":60}});
                let look = look.as_object().unwrap().clone();
                n.as_object_mut().unwrap().extend(look);
                n
            }
        }
    };
    let square = |look: Value| {
        let mut all = frame(look);
        all["bounds"] = json!({"x":0,"y":0,"width":SIDE,"height":SIDE});
        all
    };
    let draw = |name: &str, place: &dyn Fn([f64; 4]) -> [f64; 4], pane: Value, zoom: f64| {
        let mut nodes = vec![square(json!({}))];
        for (i, (bounds, fill)) in ground.iter().enumerate() {
            let id = format!("ground{i}");
            nodes.push(boxed(&id, "frame", place(*bounds), json!({ "fill": fill })));
        }
        nodes.push(pane);
        let side = (SIDE * zoom) as u16;
        both(name, &shown(nodes, zoom), (side, side), PARITY)
    };
    for (effect, look) in effects {
        // In the middle, and over two edges of the frame.
        for (i, bounds) in [[30.0, 40.0, 100.0, 60.0], [90.0, 110.0, 100.0, 70.0]]
            .into_iter()
            .enumerate()
        {
            for zoom in [1.0, 2.0] {
                let fill = if effect == "layer" {
                    "#35c2a0"
                } else {
                    "#ffffff20"
                };
                let is_box = !look.is_null();
                let look = match is_box {
                    true => json!({"fill":fill,"radius":[20,8,20,0],"effects":[look]}),
                    false => json!({}),
                };
                let pane = |bounds: [f64; 4], look: Value| match is_box {
                    true => boxed("pane", "frame", bounds, look),
                    false => drawn(effect, bounds, look),
                };
                let upright = pane(bounds, look.clone());
                let name = format!("upright-{effect}-{i}-{zoom}");
                let upright = draw(&name, &|bounds| bounds, upright, zoom);
                for (way, turn, seen, from) in &ways {
                    // Its box has the same middle as what is seen, and its own sides.
                    let [x, y, w, h] = seen(bounds);
                    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
                    let own = [
                        cx - bounds[2] / 2.0,
                        cy - bounds[3] / 2.0,
                        bounds[2],
                        bounds[3],
                    ];
                    let mut look = look.clone();
                    let turn = turn.as_object().unwrap().clone();
                    look.as_object_mut().unwrap().extend(turn);
                    let name = format!("{way}-{effect}-{i}-{zoom}");
                    let turned = draw(&name, seen, pane(own, look), zoom);
                    let side = turned.width as usize;
                    let mut most = 0;
                    for (k, pixel) in turned.rgba.as_chunks::<4>().0.iter().enumerate() {
                        let [x, y] = from(k % side, k / side, side - 1);
                        let other = upright.at(x as u32, y as u32);
                        let apart = (0..4).map(|c| pixel[c].abs_diff(other[c]));
                        most = most.max(apart.max().unwrap());
                    }
                    println!("{name}: {most} of 255");
                    assert!(most <= 6, "{name}: {most}");
                }
            }
        }
    }
}

/// Beyond the root frame there is nothing, and a tilted pane has corners there: what it shows near the edge
/// of the frame is still what is in it.
#[test]
fn a_tilted_pane_at_a_corner_of_the_frame_shows_no_hole() {
    let ground = "#35c2a0";
    for (name, effect) in [
        (
            "sharp",
            json!({"type":"glass","radius":0,"refraction":1,"depth":30,"lightIntensity":0}),
        ),
        (
            "frosted",
            json!({"type":"glass","radius":4,"refraction":1,"depth":30,"lightIntensity":0}),
        ),
        ("growing", json!({"type":"backdrop-blur","radius":[0,9]})),
    ] {
        for angle in [20.0, 45.0, -70.0] {
            let look = json!({"rotate":angle,"radius":12,"effects":[effect]});
            let pane = boxed("pane", "frame", [130.0, 100.0, 110.0, 70.0], look);
            let nodes = vec![frame(json!({ "fill": ground })), pane];
            let name = format!("corner-{name}-{angle}");
            let drawn = both(&name, &shown(nodes, 2.0), size(2.0), PARITY);
            check(&name, &drawn, 2.0, 3.0, |_, _| Some(color(ground)));
        }
    }
}

#[test]
fn a_blurred_card_turns_as_one_picture() {
    let place = [50.0, 50.0, 100.0, 60.0];
    for (angle, flip) in [(0.0, "none"), (30.0, "none"), (90.0, "x"), (-70.0, "y")] {
        let nodes = |effects: Value| {
            let look = json!({"fill":"#2456d6","radius":[24,4,12,0],"rotate":angle,"flip":flip,
                "shadow":[{"y":6,"blur":8,"color":"#13182a80"}],"effects":effects});
            let mark = json!({"fill":"#ffcc00","rotate":45});
            vec![
                frame(json!({"fill":"transparent"})),
                boxed("card", "frame", place, look),
                boxed("mark", "card", [60.0, 60.0, 24.0, 24.0], mark),
                text("t", "card", [90.0, 70.0], "Turned", 14.0),
            ]
        };
        for zoom in [1.0, 2.0] {
            let sharp = cpu(&shown(nodes(json!([])), zoom), size(zoom));
            let all = [0.0, 0.0, 200.0, 160.0];
            let expected = gaussian(&sharp, 4.0, zoom, false, all);
            let blur = json!([{"type":"blur","radius":4}]);
            let name = format!("turned-blur-{angle}-{zoom}");
            let drawn = both(&name, &shown(nodes(blur), zoom), size(zoom), PARITY);
            check(&name, &drawn, zoom, 8.0, |_, i| Some(expected[i]));
        }
    }
}

/// Every kind of node, paint, line, shadow and effect, upright, turned, by a quarter and mirrored, as
/// both backends draw it, and with the plans of the board.
#[test]
fn every_look_turns_on_both_backends() {
    let fade = json!([[0, "#ffd36b"], [1, "#1d3f8f"]]);
    let line = |look: Value| {
        let mut line = json!({"color":["#13182a","#13182a","#13182a","#13182a"],
            "width":[2,2,2,2],"align":"center"});
        let look = look.as_object().unwrap().clone();
        line.as_object_mut().unwrap().extend(look);
        line
    };
    let icon = "M12 2l3 7h7l-5.5 4.5L18.5 21 12 16.5 5.5 21l2-7.5L2 9h7z";
    let looks = [
        (
            "frame",
            json!({"fill":{"type":"linear","angle":60,"stops":fade},"radius":[12,2,2,12]}),
        ),
        (
            "frame",
            json!({"extraFills":[{"type":"conic","stops":fade}],"radius":14,"cornerSmoothing":1}),
        ),
        (
            "frame",
            json!({"extraFills":[{"type":"diamond","stops":fade}],"stroke":line(json!({}))}),
        ),
        (
            "frame",
            json!({"extraFills":[{"type":"image","assetId":HOLES,"fit":"tile","scale":0.5}],
            "stroke":line(json!({"dash":[6,3],"cap":"round"})),"radius":10}),
        ),
        (
            "frame",
            json!({"fill":"#ffffff","radius":8,
            "shadow":[{"x":4,"y":6,"blur":10,"color":"#13182a99"},
                {"x":3,"y":3,"blur":6,"color":"#d62456cc","inset":true}]}),
        ),
        (
            "image",
            json!({"assetId":SKY,"fit":"cover","radius":[0,16,0,16]}),
        ),
        (
            "vector",
            json!({"vector":{"viewBox":[0,0,24,24],"parts":[{"d":icon}],
            "fill":{"type":"linear","stops":fade},
            "stroke":{"color":"#13182a","width":1.5,"join":"miter"},
            "shadow":[{"x":2,"y":3,"blur":3,"color":"#13182a99"}]}}),
        ),
        (
            "frame",
            json!({"fill":"#34c759","mask":{"type":"linear","angle":90,
            "stops":[[0,"#000"],[1,"#0000"]]}}),
        ),
        (
            "frame",
            json!({"fill":"#5856d6","effects":[{"type":"texture","size":4,"radius":5}]}),
        ),
        (
            "frame",
            json!({"fill":{"type":"linear","stops":fade},
            "effects":[{"type":"halftone","size":5}]}),
        ),
        (
            "frame",
            json!({"extraFills":[{"type":"noise","size":3,"density":0.5}],"opacity":0.7}),
        ),
        ("frame", json!({"fill":"#ff2d55","blendMode":"multiply"})),
    ];
    let ways = [
        json!({}),
        json!({"rotate":30}),
        json!({"rotate":90}),
        json!({"rotate":-70,"flip":"x"}),
        json!({"flip":"y"}),
    ];
    let (across, down) = (62.0, 46.0);
    let bounds = [0.0, 0.0, across * looks.len() as f64 + 62.0, down * 5.0];
    let paper = json!({"type":"linear","angle":0,"stops":[[0,"#f4f6fa"],[1,"#dfe7f5"]]});
    let paper = json!({"fill":paper,"clip":true});
    let mut nodes = vec![node("sheet", None, "frame", bounds, paper)];
    for (row, way) in ways.iter().enumerate() {
        let y = down * row as f64;
        for (column, (kind, look)) in looks.iter().enumerate() {
            let mut look = look.clone();
            look.as_object_mut()
                .unwrap()
                .extend(way.as_object().unwrap().clone());
            let id = format!("{column}-{row}");
            let place = [12.0 + across * column as f64, y + 9.0, 40.0, 28.0];
            nodes.push(node(&id, Some("sheet"), kind, place, look));
        }
        let mut word = text(
            &format!("text{row}"),
            "sheet",
            [across * looks.len() as f64 + 4.0, y + 12.0],
            "Rag 4",
            17.0,
        );
        word["textStroke"] = json!({"paint":"#ffcc00","width":1,"align":"outside"});
        word["textShadow"] = json!([{"x":2,"y":3,"blur":2,"color":"#13182a80"}]);
        word["decoration"] = json!({"line":"underline","offset":2,"thickness":1.5});
        let way = way.as_object().unwrap().clone();
        word.as_object_mut().unwrap().extend(way);
        nodes.push(word);
    }
    for zoom in [1.0, 2.5] {
        let picture = shown(nodes.clone(), zoom);
        let size = ((bounds[2] * zoom) as u16, (bounds[3] * zoom) as u16);
        let layered = both(&format!("turned-looks-{zoom}"), &picture, size, PARITY);
        let options = EncodeOptions {
            direct: true,
            ..picture.options
        };
        let name = format!("turned-looks-direct-{zoom}");
        let direct = both(&name, &Shown { options, ..picture }, size, PARITY);
        let apart = direct.apart(&layered);
        assert!(apart.beyond == 0, "{apart:?}");
    }
}

/// Blurs that are too wide for a filter are computed, in quarters where corners differ and in rows for
/// glyphs. Turned they have no seams: they are as near to the filter as upright ones.
#[test]
fn computed_shadows_have_no_seams_when_they_turn() {
    let nodes = |angle: f64| {
        let shadow = json!([{"y":4,"blur":36,"color":"#13182a"}]);
        let look = json!({"fill":"#ffffff","radius":[36,0,12,0],"rotate":angle,"shadow":shadow});
        let mut word = text("t", "frame", [60.0, 100.0], "Soft", 40.0);
        word["textShadow"] = shadow;
        word["rotate"] = json!(angle);
        vec![
            frame(json!({})),
            boxed("card", "frame", [50.0, 20.0, 100.0, 60.0], look),
            word,
        ]
    };
    let mut upright = None;
    for angle in [0.0, 90.0, 180.0, 33.0, -50.0] {
        let with = |widest_blur: f64| {
            let picture = shown(nodes(angle), 1.0);
            let options = EncodeOptions {
                widest_blur,
                ..picture.options
            };
            Shown { options, ..picture }
        };
        let filtered = cpu(&with(0.0), SIZE);
        let computed = both(&format!("wide-{angle}"), &with(4.0), SIZE, PARITY);
        let apart = filtered.apart(&computed);
        println!("{angle}°: {apart:?}");
        let upright = *upright.get_or_insert(apart.most);
        assert!(apart.most <= upright + 2, "{angle}°: {apart:?}");
    }
}

/// What a turned node is put on, and what blends in it, which ends there as in CSS.
#[test]
fn a_mode_works_on_a_turned_node_and_ends_in_it() {
    let place = [60.0, 50.0, 80.0, 40.0];
    let inner = [80.0, 60.0, 40.0, 20.0];
    let nodes = |card: Value, own: Value| {
        vec![
            frame(json!({"fill":"#ffcc00"})),
            boxed("card", "frame", place, card),
            boxed("own", "card", inner, own),
        ]
    };
    let times = |a: &str, b: &str| {
        let (a, b) = (color(a), color(b));
        std::array::from_fn(|k| a[k] * b[k] / 255.0)
    };
    let cards = [
        // The card with what is in it, on the frame.
        (
            json!({"fill":"#80c0ff","rotate":30,"blendMode":"multiply"}),
            json!({"fill":"#ff80ff"}),
            [times("#80c0ff", "#ffcc00"), times("#ff80ff", "#ffcc00")],
        ),
        // What is in it, on the card.
        (
            json!({"fill":"#80c0ff","rotate":30}),
            json!({"fill":"#ff80ff","blendMode":"multiply"}),
            [color("#80c0ff"), times("#ff80ff", "#80c0ff")],
        ),
        // A card without a fill has nothing to blend it with.
        (
            json!({"rotate":30}),
            json!({"fill":"#ff80ff","blendMode":"multiply"}),
            [color("#ffcc00"), color("#ff80ff")],
        ),
    ];
    for (i, (card, own, [around, within])) in cards.into_iter().enumerate() {
        for direct in [false, true] {
            let picture = shown(nodes(card.clone(), own.clone()), 1.0);
            let options = EncodeOptions {
                direct,
                ..picture.options
            };
            let picture = Shown { options, ..picture };
            let drawn = both(&format!("turned-mode-{i}-{direct}"), &picture, SIZE, PARITY);
            check(&format!("mode {i} {direct}"), &drawn, 1.0, 1.5, |at, _| {
                let (deep, own) = (inside(place, 30.0, at), inside(inner, 30.0, at));
                match () {
                    () if deep.abs() <= 1.0 || own.abs() <= 1.0 => None,
                    () if own > 0.0 => Some(within),
                    () if deep > 0.0 => Some(around),
                    () => Some(color("#ffcc00")),
                }
            });
        }
    }
}

/// A turned mask, by its alpha and by its luminance with and without a picture of its own, and a `mask` that
/// turns with its node.
#[test]
fn masks_turn() {
    let place = [60.0, 40.0, 80.0, 80.0];
    let band = |id: &str, y: f64, fill: &str| {
        boxed(id, "frame", [0.0, y, 200.0, 80.0], json!({"fill":fill}))
    };
    let kinds = [
        (json!({"fill":"#000000","isMask":"alpha"}), 1.0),
        (json!({"fill":"#00000080","isMask":"alpha"}), 128.0 / 255.0),
        (
            json!({"fill":"#808080","isMask":"luminance"}),
            128.0 / 255.0,
        ),
        // Two fills need a picture.
        (
            json!({"fill":"#ff0000","extraFills":["#808080"],"isMask":"luminance"}),
            128.0 / 255.0,
        ),
    ];
    for (i, (mask, through)) in kinds.into_iter().enumerate() {
        let mut mask = mask;
        mask["rotate"] = json!(45);
        let nodes = vec![
            frame(json!({})),
            boxed("m", "frame", place, mask),
            band("red", 0.0, "#ff0000"),
            band("blue", 80.0, "#0000ff"),
        ];
        let drawn = both(
            &format!("turned-mask-{i}"),
            &shown(nodes, 1.0),
            SIZE,
            PARITY,
        );
        check(&format!("mask {i}"), &drawn, 1.0, 2.0, |at, _| {
            let deep = inside(place, 45.0, at);
            let own = if at[1] < 80.0 { "#ff0000" } else { "#0000ff" };
            let own = color(own);
            match () {
                () if deep.abs() <= 2.0 || (at[1] - 80.0).abs() <= 1.0 => None,
                () if deep < 0.0 => Some(color("#ffffff")),
                () => Some(own.map(|v| v * through + 255.0 * (1.0 - through))),
            }
        });
    }
    // From full at its left side to nothing at its right one, which turned is its lower side.
    let fade = json!({"type":"linear","angle":90,"stops":[[0,"#000"],[1,"#0000"]]});
    let look = json!({"fill":"#000000","mask":fade,"rotate":90});
    let nodes = vec![frame(json!({})), boxed("card", "frame", place, look)];
    let drawn = both("turned-fade", &shown(nodes, 1.0), SIZE, PARITY);
    check("a fade", &drawn, 1.0, 2.0, |at, _| {
        let deep = inside(place, 90.0, at);
        let through = 1.0 - (at[1] - 40.0) / 80.0;
        let own = [255.0 * (1.0 - through); 3];
        match () {
            () if deep.abs() <= 1.0 => None,
            () if deep < 0.0 => Some(color("#ffffff")),
            () => Some([own[0], own[1], own[2], 255.0]),
        }
    });
}

/// A pattern repeats a turned node upright, as it is laid out, and turns with the node it paints.
#[test]
fn a_pattern_repeats_the_upright_node_and_turns_with_the_other() {
    let tile = [0.0, 0.0, 20.0, 10.0];
    let source = json!({"fill":"#2456d6","rotate":45,"opacity":0});
    let place = [60.0, 30.0, 80.0, 100.0];
    let paint = json!([{"type":"pattern","nodeId":"dash","gap":10}]);
    let look = json!({"extraFills":paint,"rotate":30});
    let nodes = vec![
        frame(json!({})),
        boxed("dash", "frame", tile, source),
        boxed("card", "frame", place, look),
    ];
    let drawn = both("turned-pattern", &shown(nodes, 1.0), SIZE, PARITY);
    check("a pattern", &drawn, 1.0, 8.0, |at, _| {
        let deep = inside(place, 30.0, at);
        let [dx, dy] = from_middle(place, 30.0, at);
        // How deep it is in a stretch of `long`, one of which begins every `step`.
        let in_one = |at: f64, long: f64, step: f64| match at.rem_euclid(step) {
            at if at < long => at.min(long - at),
            at => -(at - long).min(step - at),
        };
        let dash = in_one(dx + 40.0, 20.0, 30.0).min(in_one(dy + 50.0, 10.0, 20.0));
        match () {
            () if deep.abs() <= 1.5 || deep > 0.0 && dash.abs() <= 1.5 => None,
            () if deep > 0.0 && dash > 0.0 => Some(color("#2456d6")),
            () => Some(color("#ffffff")),
        }
    });
}

/// Copies are where they belong, one over the other, below the opacity, the turn and the effect of the node.
#[test]
fn copies_are_painted_in_their_places() {
    let place = [30.0, 30.0, 30.0, 20.0];
    let repeat = json!({"type":"linear","count":4,"offset":[20,25]});
    let nodes = |look: Value| {
        let mut own = json!({"fill":"#2456d6"});
        let look = look.as_object().unwrap().clone();
        own.as_object_mut().unwrap().extend(look);
        let mark = [30.0, 30.0, 5.0, 20.0];
        vec![
            frame(json!({})),
            boxed("card", "frame", place, own),
            boxed("mark", "card", mark, json!({"fill":"#ffcc00"})),
        ]
    };
    let all = json!({"repeat":repeat,"opacity":0.5});
    let drawn = both("repeat-linear", &shown(nodes(all), 1.0), SIZE, PARITY);
    check("a linear repeat", &drawn, 1.0, 1.0, |[x, y], _| {
        let mut found = color("#ffffff");
        for k in 0..4 {
            let (x, y) = (
                x - 30.0 - 20.0 * f64::from(k),
                y - 30.0 - 25.0 * f64::from(k),
            );
            if (0.0..30.0).contains(&x) && (0.0..20.0).contains(&y) {
                let own = color(if x < 5.0 { "#ffcc00" } else { "#2456d6" });
                // Not through one another: they are one picture.
                found = own.map(|v| 0.5 * v + 127.5);
            }
        }
        Some(found)
    });

    // Twelve hours about the middle of the frame, and all of them turned by half of one.
    let place = [95.0, 10.0, 10.0, 20.0];
    let hours = |look: Value| {
        let mut own = json!({"fill":"#13182a",
            "repeat":{"type":"radial","count":12,"center":[0.5,3.5]}});
        let look = look.as_object().unwrap().clone();
        own.as_object_mut().unwrap().extend(look);
        vec![frame(json!({})), boxed("hour", "frame", place, own)]
    };
    let drawn = both("repeat-radial", &shown(hours(json!({})), 1.0), SIZE, PARITY);
    let hour = |at: [f64; 2], angle: f64| {
        let (dx, dy) = (at[0] - 100.0, at[1] - 80.0);
        let (sin, cos) = angle.to_radians().sin_cos();
        let at = [100.0 + dx * cos + dy * sin, 80.0 + dy * cos - dx * sin];
        inside(place, 0.0, at)
    };
    check("a radial repeat", &drawn, 1.0, 1.0, |at, _| {
        let deep = (0..12).map(|k| hour(at, 30.0 * f64::from(k)));
        let deep = deep.fold(f64::MIN, f64::max);
        let own = if deep > 0.0 { "#13182a" } else { "#ffffff" };
        (deep.abs() > 1.0).then(|| color(own))
    });
    // A blur is of all of them at once.
    let blur = json!({"effects":[{"type":"blur","radius":3}]});
    let sharp = |look: Value| {
        let mut nodes = hours(look);
        nodes[0]["fill"] = json!("transparent");
        nodes
    };
    let expected = cpu(&shown(sharp(json!({})), 1.0), SIZE);
    let expected = gaussian(&expected, 3.0, 1.0, false, [0.0, 0.0, 200.0, 160.0]);
    let drawn = both("repeat-blur", &shown(sharp(blur), 1.0), SIZE, PARITY);
    check("blurred copies", &drawn, 1.0, 8.0, |_, i| Some(expected[i]));
}

/// Copies in copies, a layer effect in them, which has one picture for all, and an open end.
#[test]
fn copies_of_copies_share_their_pictures() {
    let place = [10.0, 10.0, 12.0, 12.0];
    let dot = json!({"fill":"#d62456","radius":6,"effects":[{"type":"blur","radius":1.5}]});
    let rows = json!({"repeat":{"type":"linear","count":4,"offset":[0,38]}});
    let columns = json!({"repeat":{"type":"linear","count":5,"offset":[40,0]}});
    let repeated = shown(
        vec![
            frame(json!({})),
            boxed("rows", "frame", [10.0, 10.0, 180.0, 12.0], rows),
            boxed("columns", "rows", place, columns),
            boxed("dot", "columns", place, dot.clone()),
        ],
        2.0,
    );
    let mut each = vec![frame(json!({}))];
    for k in 0..20 {
        let (x, y) = (
            10.0 + 40.0 * f64::from(k % 5),
            10.0 + 38.0 * f64::from(k / 5),
        );
        each.push(boxed(
            &format!("d{k}"),
            "frame",
            [x, y, 12.0, 12.0],
            dot.clone(),
        ));
    }
    let drawn = both("repeat-nested", &repeated, size(2.0), PARITY);
    let expected = cpu(&shown(each, 2.0), size(2.0));
    let apart = drawn.apart(&expected);
    assert!(apart.most <= 1, "{apart:?}");
    let shows = |x: u32, y: u32| drawn.at(x, y)[1] < 128;
    assert!(shows(32, 32) && shows(2 * 176, 2 * 130) && !shows(70, 32));
}

/// The layer of a part that blends ends along a slanted line in a turned node. Where the frames around it leave of
/// that only the corner of its box, the renderer has nothing to blend.
#[test]
fn a_layer_that_blends_nothing_of_a_turned_node_is_drawn() {
    let clip = json!({"clip":true});
    let turned = json!({"fill":"#4a9d6e","rotate":-85,
        "extraFills":[{"type":"solid","color":"#d2a13f80","blendMode":"screen"}]});
    for step in 0..24 {
        let (x, y) = (130.0 + f64::from(step % 6), -5.0 + f64::from(step / 6));
        let nodes = vec![
            node(
                "frame",
                None,
                "frame",
                [x + 36.0, y + 21.0, 14.0, 22.0],
                clip.clone(),
            ),
            boxed(
                "card",
                "frame",
                [x + 3.5, y + 28.0, 48.0, 106.0],
                clip.clone(),
            ),
            boxed("bar", "card", [x, y, 14.0, 106.0], turned.clone()),
        ];
        let name = format!("turned-blend-{step}");
        both(&name, &shown(nodes, 1.0), SIZE, PARITY);
    }
}
