//! Shapes that are joined, strokes that taper (Task 65, P9), against what the outlines of their parts
//! cover of every pixel, found by looking at places in it.
use crate::support::{both, cpu, node, Drawn, Pixels, PARITY};
use crate::text::{blur, halves, near, pixels};
use fagent_paint_vello::vello_common::kurbo::{flatten, BezPath, Point, Shape as _};
use serde_json::{json, Value};

pub const DISC: &str = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z";
const SIDE: u16 = 96;

pub fn vector(id: &str, [x, y]: [f64; 2], side: f64, look: Value) -> Value {
    let mut own = json!({"viewBox":[0,0,24,24]});
    let look = look.as_object().unwrap().clone();
    own.as_object_mut().unwrap().extend(look);
    node(
        id,
        None,
        "vector",
        [x, y, side, side],
        json!({"vector":own}),
    )
}

/// `nodes` on a white sheet, with the image `halves`.
pub fn sheet(nodes: Vec<Value>, scale: f64) -> Drawn {
    let bounds = [0.0, 0.0, 4000.0, 4000.0];
    let ground = node(
        "ground",
        None,
        "rectangle",
        bounds,
        json!({"fill":"#ffffff"}),
    );
    let mut drawn = Drawn::new([vec![ground], nodes].concat());
    drawn.scale = scale;
    drawn.assets.push(halves());
    drawn
}

/// An entry with its operation.
type Part = (&'static str, bool, &'static str);

fn entries(parts: &[Part]) -> Value {
    let entry = |(d, even_odd, op): &Part| {
        let mut entry = json!({ "d": d });
        if *even_odd {
            entry["fillRule"] = json!("evenodd");
        }
        if !op.is_empty() {
            entry["op"] = json!(op);
        }
        entry
    };
    parts.iter().map(entry).collect()
}

/// Shapes that a fill rule joins and others that need layers.
fn joined() -> Vec<(&'static str, Vec<Part>)> {
    let square = "M10 9h13v14h-13z";
    let star = "M12 1L18.5 21L1.5 8.5h21L5.5 21z";
    let small = "M12 7a5 5 0 1 0 0 10 5 5 0 1 0 0-10z";
    let bar = "M0 11h24v3h-24z";
    vec![
        ("union", vec![(DISC, false, ""), (square, false, "union")]),
        (
            "subtract",
            vec![(DISC, false, ""), (square, false, "subtract")],
        ),
        (
            "intersect",
            vec![(DISC, false, ""), (square, false, "intersect")],
        ),
        (
            "exclude",
            vec![(DISC, false, ""), (square, false, "exclude")],
        ),
        ("ring", vec![(DISC, false, ""), (small, false, "subtract")]),
        (
            "odd-star",
            vec![(DISC, false, ""), (star, true, "subtract")],
        ),
        (
            "star",
            vec![(star, false, "union"), (small, false, "exclude")],
        ),
        (
            "two-cuts",
            vec![
                (DISC, false, ""),
                (square, false, "subtract"),
                (bar, false, "subtract"),
            ],
        ),
        (
            "chain",
            vec![
                (DISC, false, ""),
                (square, false, "exclude"),
                (bar, false, "subtract"),
                (star, true, "intersect"),
                (small, false, "union"),
            ],
        ),
        (
            "nothing-left",
            vec![(small, false, ""), (DISC, false, "subtract")],
        ),
        (
            "and-again",
            vec![
                (small, false, ""),
                (DISC, false, "subtract"),
                (square, false, ""),
            ],
        ),
    ]
}

/// What a shape covers of every pixel, `scale` of them for a unit: of each place in it whether.
struct Covered(Vec<bool>);

/// Places across a pixel.
const FINE: usize = 12;

impl Covered {
    fn of(d: &str, even_odd: bool, scale: f64) -> Self {
        let mut lines = BezPath::new();
        flatten(BezPath::from_svg(d).unwrap(), 1e-3, |el| lines.push(el));
        let side = usize::from(SIDE) * FINE;
        let step = 1.0 / (FINE as f64 * scale);
        let is_in = |i: usize| {
            // Each row a little aside, so that an upright edge is not between the same two of all.
            let (x, y) = ((i % side) as f64, (i / side) as f64);
            let place = Point::new(x + (0.618 * y + 0.003).fract(), y + 0.503);
            let turns = lines.winding((place.to_vec2() * step).to_point());
            if even_odd {
                turns % 2 != 0
            } else {
                turns != 0
            }
        };
        Self((0..side * side).map(is_in).collect())
    }

    /// The share of each pixel.
    fn shares(&self) -> Vec<f64> {
        let side = usize::from(SIDE);
        let share = |i: usize| {
            let (x, y) = (i % side * FINE, i / side * FINE);
            let places =
                (0..FINE * FINE).filter(|k| self.0[(y + k / FINE) * side * FINE + x + k % FINE]);
            places.count() as f64 / (FINE * FINE) as f64
        };
        (0..side * side).map(share).collect()
    }
}

/// The alpha of `parts` in every pixel: that of the shapes put together by their alphas, as layers do it,
/// and that of the outline of the result. Where the edges of two shapes share a pixel they differ.
fn expected(parts: &[Part], scale: f64) -> Vec<[f64; 2]> {
    let shapes: Vec<_> = parts
        .iter()
        .map(|(d, odd, _)| Covered::of(d, *odd, scale))
        .collect();
    let shares: Vec<_> = shapes.iter().map(Covered::shares).collect();
    let mut layered = shares[0].clone();
    let mut exact = shapes[0].0.clone();
    for (k, (_, _, op)) in parts.iter().enumerate().skip(1) {
        for (a, b) in layered.iter_mut().zip(&shares[k]) {
            *a = match *op {
                "subtract" => *a * (1.0 - b),
                "intersect" => *a * b,
                "exclude" => *a + b - 2.0 * *a * b,
                _ => *a + b - *a * b,
            };
        }
        for (a, b) in exact.iter_mut().zip(&shapes[k].0) {
            *a = match *op {
                "subtract" => *a && !b,
                "intersect" => *a && *b,
                "exclude" => *a != *b,
                _ => *a || *b,
            };
        }
    }
    let exact = Covered(exact).shares();
    layered
        .into_iter()
        .zip(exact)
        .map(|(a, b)| [a, b])
        .collect()
}

/// How far the pixels of `shown` are from `paint` over white, at the alphas of `expected`: beyond 18
/// of 255 anywhere, and on how many beyond 10.
fn assert_covers(
    name: &str,
    shown: &Pixels,
    expected: &[[f64; 2]],
    paint: impl Fn(u32, u32) -> [f64; 3],
) {
    let (mut worst, mut many) = (0.0_f64, 0);
    for (((x, y), pixel), alphas) in pixels(shown).zip(expected) {
        let paint = paint(x, y);
        let off = |alpha: &f64| {
            let of = |c: usize| 255.0 - alpha * (255.0 - paint[c]);
            (0..3)
                .map(|c| (f64::from(pixel[c]) - of(c)).abs())
                .fold(0.0, f64::max)
        };
        // Some of the steps may be one outline and others layers.
        let [a, b] = alphas;
        let between = (0..=8).map(|i| a + (b - a) * f64::from(i) / 8.0);
        let off = between
            .map(|alpha| off(&alpha))
            .fold(f64::INFINITY, f64::min);
        worst = worst.max(off);
        many += usize::from(off > 10.0);
    }
    println!("{name}: {worst:.1}, {many}");
    assert!(worst <= 18.0 && many <= 25, "{name}: {worst}, {many}");
}

#[test]
fn every_op_covers_what_the_shapes_say() {
    for (name, parts) in joined() {
        let expected = expected(&parts, 4.0);
        let look = json!({"parts":entries(&parts),"fill":"#000000"});
        let look = sheet(vec![vector("v", [0.0, 0.0], 96.0, look)], 1.0);
        let shown = both(&format!("after-{name}"), &look, (SIDE, SIDE), PARITY);
        assert_covers(name, &shown, &expected, |_, _| [0.0; 3]);
    }
}

#[test]
fn every_paint_is_seen_through_the_shape() {
    let sweep =
        json!({"type":"linear","angle":60,"stops":[[0,"#ff0000"],[0.6,"#0000ff80"],[1,"#00ff00"]]});
    let fills = [
        json!("#17324d80"),
        sweep.clone(),
        json!({"type":"radial","stops":[[0,"#fc0"],[1,"#07f"]],"opacity":0.7}),
        json!({"type":"diamond","center":[0.3,0.4],"stops":[[0,"#fc0"],[1,"#07f"]]}),
        json!({"type":"image","assetId":"halves","fit":"tile","scale":0.9}),
    ];
    let all = joined();
    for (k, fill) in fills.into_iter().enumerate() {
        for (name, parts) in [&all[1], &all[3], &all[8]] {
            let expected = expected(parts, 4.0);
            // Half as strong, as one.
            let look = json!({"parts":entries(parts),"fill":fill});
            let mut icon = vector("v", [0.0, 0.0], 96.0, look);
            icon["opacity"] = json!(if k == 1 { 0.5 } else { 1.0 });
            let whole = json!({"parts":[{"d":"M-1-1h26v26h-26z"}],"fill":fill});
            let mut whole = vector("v", [0.0, 0.0], 96.0, whole);
            whole["opacity"] = icon["opacity"].clone();
            let whole = cpu(&sheet(vec![whole], 1.0), (SIDE, SIDE));
            let name = format!("after-paint-{k}-{name}");
            let shown = both(&name, &sheet(vec![icon], 1.0), (SIDE, SIDE), PARITY);
            assert_covers(&name, &shown, &expected, |x, y| {
                let [r, g, b, _] = whole.at(x, y).map(f64::from);
                [r, g, b]
            });
        }
    }
}

#[test]
fn a_list_of_fills_paints_the_shape_as_a_path_with_the_same_outline() {
    // The same ring by a fill rule, and by a shape that this does not know to be the same.
    let ring = "M4 4h16v16h-16z M8 8h8v8h-8z";
    let one = json!([{"d":ring,"fillRule":"evenodd"}]);
    let two = json!([{"d":"M4 4h16v16h-16z"},{"d":"M8 8h8v8h-8zM8 8h8v8h-8z","op":"subtract"}]);
    let list = json!([{"type":"linear","stops":[[0,"#ff0"],[1,"#f0f8"]],"blendMode":"multiply"},
        {"type":"solid","color":"#0ff8","blendMode":"difference"}]);
    for fill in ["#336699", "#33669980"] {
        for shadow in [
            json!([]),
            json!([{"x":3,"y":4,"color":"#a00c"},{"x":8,"blur":3,"color":"#0a08","blendMode":"multiply"}]),
        ] {
            let shown = |parts: &Value| {
                let look = json!({"parts":parts,"fill":fill,"extraFills":list,"shadow":shadow});
                let under = vector(
                    "u",
                    [12.0, 0.0],
                    40.0,
                    json!({"parts":[{"d":DISC}],"fill":"#fa3"}),
                );
                both(
                    "after-list",
                    &sheet(vec![under, vector("v", [0.0, 0.0], 48.0, look)], 2.0),
                    (120, 120),
                    PARITY,
                )
            };
            let apart = shown(&one).apart(&shown(&two));
            assert!(apart.most <= 3, "{fill}: {apart:?}");
        }
    }
}

#[test]
fn a_joined_shape_casts_one_shadow() {
    let parts = joined().swap_remove(8).1;
    let look = |shadow: Value| json!({"parts":entries(&parts),"fill":"#000000","shadow":shadow});
    let sharp = cpu(
        &sheet(vec![vector("v", [20.0, 20.0], 60.0, look(json!([])))], 1.0),
        (100, 100),
    );
    let moved = |blur: f64, widest: f64| {
        let shadow = json!([{"x":2000,"blur":blur,"color":"#000000"}]);
        let mut soft = sheet(vec![vector("v", [-1980.0, 20.0], 60.0, look(shadow))], 1.0);
        soft.options.widest_blur = widest;
        both(
            &format!("after-shadow-{blur}-{widest}"),
            &soft,
            (100, 100),
            PARITY,
        )
    };
    let hard = moved(0.0, 0.0).apart(&sharp);
    assert!(hard.most <= 1, "{hard:?}");
    // By the filter, and computed.
    for widest in [0.0, 1.0] {
        let soft = moved(6.0, widest);
        let off = (0..400).map(|i| {
            let at = (5 * (i % 20) + 2, 5 * (i / 20) + 2);
            (255.0 - f64::from(soft.at(at.0, at.1)[0]) - blur(&sharp, 3.0, at)).abs()
        });
        let worst = off.fold(0.0, f64::max);
        println!("{widest}: {worst}");
        assert!(worst <= 6.0, "{widest}: {worst}");
    }
}

#[test]
fn a_taper_covers_the_same_as_its_outline_drawn_as_a_path() {
    let stroke = |cap: &str, join: &str, taper: Value| json!({"color":"#000000","width":5,"cap":cap,"join":join,"taper":taper});
    // Its outline, by hand.
    for (d, look, outline) in [
        (
            "M4 12h16",
            stroke("butt", "miter", json!([1, 0])),
            "M4 9.5L20 12L4 14.5z",
        ),
        (
            "M4 12h16",
            stroke("square", "miter", json!([0.4, 0.8])),
            "M3 11h1L20 10h2v4h-2L4 13H3z",
        ),
        // Down and to the right, where the line is half as wide in the middle.
        (
            "M6 4v12h12",
            stroke("butt", "bevel", json!([0, 1])),
            "M6 4L4.75 16L6 17.25L18 18.5v-5L7.108 14.635z",
        ),
    ] {
        let shown = |look: Value| {
            both(
                "after-taper",
                &sheet(vec![vector("v", [0.0, 0.0], 96.0, look)], 1.0),
                (SIDE, SIDE),
                PARITY,
            )
        };
        let tapered = shown(json!({"parts":[{"d":d}],"stroke":look}));
        let apart = tapered.apart(&shown(json!({"parts":[{"d":outline}],"fill":"#000000"})));
        assert!(apart.beyond <= 4 && apart.most <= 40, "{d}: {apart:?}");
    }
}

/// A sheet of all of it to look at.
#[test]
fn a_sheet_of_shapes_and_tapers_is_alike_on_both() {
    let mut nodes = Vec::new();
    let mut place = (0..).map(|k| {
        [
            16.0 + 88.0 * f64::from(k % 8),
            16.0 + 88.0 * f64::from(k / 8),
        ]
    });
    let sweep = json!({"type":"linear","angle":135,"stops":[[0,"#2563eb"],[1,"#db2777"]]});
    for (k, (name, parts)) in joined().iter().enumerate() {
        let fill = if k % 2 == 0 {
            sweep.clone()
        } else {
            json!("#0f766ecc")
        };
        let shadow = json!([{"y":3,"blur":6,"color":"#0006"}]);
        let look = json!({"parts":entries(parts),"fill":fill,"shadow":shadow});
        nodes.push(vector(name, place.next().unwrap(), 72.0, look));
    }
    let wave = "M2 14C6 2 10 2 12 12S18 22 22 10";
    let check = "M4 13l5 5L20 6";
    for (k, (d, taper)) in [
        (wave, [1.0, 0.0]),
        (wave, [0.0, 1.0]),
        (check, [0.2, 1.0]),
        (DISC, [1.0, 0.1]),
        (wave, [1.0, 0.4]),
        (check, [1.0, 0.0]),
    ]
    .into_iter()
    .enumerate()
    {
        let cap = ["round", "butt", "square"][k % 3];
        let join = ["round", "miter", "bevel"][k / 2 % 3];
        let color = if k % 2 == 0 {
            json!("#0f172a")
        } else {
            sweep.clone()
        };
        let stroke = json!({"color":color,"width":4,"cap":cap,"join":join,"taper":taper});
        let shadow = json!([{"y":3,"blur":6,"color":"#0006"}]);
        nodes.push(vector(
            &format!("taper-{k}"),
            place.next().unwrap(),
            72.0,
            json!({"parts":[{"d":d}],"stroke":stroke,"shadow":shadow}),
        ));
    }
    let shown = both("after-sheet", &sheet(nodes, 2.0), (1440, 560), PARITY);
    assert!(near(shown.at(4, 4), [255; 4], 0));
}
