//! Text along a path (Task 65, P9), against the same text on a straight line.
use crate::support::{both, cpu, node, Drawn, Pixels, PARITY};
use crate::text::{halves, near, pixels};
use fagent_paint_vello::vello_common::kurbo::{Point, Rect, Vec2};
use serde_json::{json, Value};

/// `nodes` on a white sheet, with the image `halves`.
fn sheet(nodes: Vec<Value>, scale: f64) -> Drawn {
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

const SIZE: (u16, u16) = (300, 200);
const WHITE: [u8; 4] = [255; 4];

/// `words`, `width` px long, in a box of 260 × 160 px at 20, 20.
fn text(words: &str, width: f64, look: Value) -> Value {
    let line = json!({"text":words,"x":0,"y":60,"width":width});
    let base =
        json!({"fill":"#1f2a44","fontId":"bold","fontSize":32,"lineHeight":40,"lines":[line]});
    let mut n = node("t", None, "text", [20.0, 20.0, 260.0, 160.0], base);
    n.as_object_mut()
        .unwrap()
        .extend(look.as_object().unwrap().clone());
    n
}

fn along(path: &str, offset: f64, [x, y, w, h]: [f64; 4]) -> Value {
    json!({"path":path,"offset":offset,"bounds":{"x":x,"y":y,"width":w,"height":h}})
}

fn shown(name: &str, words: &str, look: Value) -> Pixels {
    both(
        name,
        &sheet(vec![text(words, 180.0, look)], 1.0),
        SIZE,
        PARITY,
    )
}

/// The middle of the ink and how much there is.
fn middle(of: &Pixels) -> (Point, f64) {
    let ink = |p: [u8; 4]| f64::from(255 - p[0]) / 255.0;
    let (mut sum, mut all) = (Vec2::ZERO, 0.0);
    for ((x, y), p) in pixels(of) {
        sum += Vec2::new(f64::from(x) + 0.5, f64::from(y) + 0.5) * ink(p);
        all += ink(p);
    }
    ((sum / all).to_point(), all)
}

fn looks() -> Vec<(&'static str, Value)> {
    let sweep = json!({"type":"linear","angle":90,"stops":[[0,"#ff0000"],[1,"#0000ff"]]});
    let line = |align: &str, paint: Value| json!({"paint":paint,"width":2,"align":align});
    vec![
        ("plain", json!({})),
        ("faint", json!({"fill":"#1f2a4480","opacity":0.7})),
        ("paint", json!({ "fill": sweep })),
        (
            "image",
            json!({"fill":{"type":"image","assetId":"halves","fit":"fit"}}),
        ),
        (
            "outside",
            json!({"textStroke":line("outside", json!("#f97316"))}),
        ),
        (
            "hollow",
            json!({"fill":"#ffffff00","textStroke":line("outside", sweep.clone())}),
        ),
        (
            "inside",
            json!({"fill":"#fde68a","textStroke":line("inside", json!("#b45309"))}),
        ),
        (
            "center",
            json!({"fill":"#fde68a","textStroke":line("center", sweep.clone())}),
        ),
        (
            "shadow",
            json!({"textShadow":[{"x":2,"y":4,"blur":4,"color":"#0008"},{"x":-3,"color":"#0a08"}]}),
        ),
        (
            "tracked",
            json!({"letterSpacing":3,"fontFeatures":{"liga":0}}),
        ),
    ]
}

/// On a straight path a text is what it is without one, whatever it looks like.
#[test]
fn a_straight_path_changes_nothing() {
    for (name, look) in looks() {
        let plain = shown(&format!("along-{name}-plain"), "Åg ffi (W)", look.clone());
        let mut bent = look;
        bent["textPath"] = along("M-10 60h260", 10.0, [-10.0, 60.0, 260.0, 0.0]);
        let apart = plain.apart(&shown(&format!("along-{name}-path"), "Åg ffi (W)", bent));
        assert!(apart.most <= 2, "{name}: {apart:?}");
    }
}

/// Down a path the same text is turned by a quarter, pixel by pixel.
#[test]
fn an_upright_path_turns_the_text() {
    let level = shown(
        "along-level",
        "Åg ffi",
        json!({"textPath":along("M0 60h200", 0.0, [0.0, 60.0, 200.0, 0.0])}),
    );
    // The place 20, 80 stays, what is right of it goes down.
    let down = shown(
        "along-down",
        "Åg ffi",
        json!({"textPath":along("M60 0v200", 0.0, [60.0, 0.0, 0.0, 200.0])}),
    );
    let mut ink = 0;
    for ((x, y), p) in pixels(&level).filter(|((x, y), _)| *x < 195 && *y < 100) {
        let (right, up) = (x as i32 - 20, 80 - y as i32 - 1);
        let place = (80 + up, 20 + right);
        if place.0 >= 0 && place.1 >= 0 {
            assert!(
                near(down.at(place.0 as u32, place.1 as u32), p, 6),
                "{x}, {y}"
            );
            ink += usize::from(p != WHITE);
        }
    }
    assert!(ink > 1000, "{ink}");
}

/// A letter on a circle is turned about the middle of its baseline, with the mark on it and, as in a
/// browser, the space after it, and stands on the circle.
#[test]
fn letters_stand_on_a_circle_with_their_middle() {
    let arc = |offset: f64| {
        along(
            "M50 130A80 80 0 0 1 210 130",
            offset,
            [50.0, 50.0, 160.0, 80.0],
        )
    };
    // The last one is an x with a circumflex, which the font has no glyph of its own for.
    let letters = [("o", 0.0), ("o", 12.0), ("o", -6.0), ("x\u{302}", 0.0)];
    for (letter, space) in letters {
        let look = json!({"letterSpacing":space});
        let (level, whole) = middle(&shown("along-letter", letter, look.clone()));
        // From the origin of the line, which is at 20, 80.
        let from = level - Point::new(20.0, 80.0);
        let wide = width(letter) + space;
        for step in 0..12 {
            let offset = 10.0 + 18.0 * f64::from(step);
            let mut look = look.clone();
            look["textPath"] = arc(offset);
            let (place, ink) = middle(&shown("along-circle", letter, look));
            let angle = (offset + wide / 2.0) / 80.0;
            let foot = Point::new(150.0 - 80.0 * angle.cos(), 150.0 - 80.0 * angle.sin());
            let way = Vec2::new(angle.sin(), -angle.cos());
            let expected = foot + way * (from.x - wide / 2.0) + way.turn_90() * from.y;
            assert!(
                (place - expected).hypot() < 0.15,
                "{letter} {offset}: {place:?} {expected:?}"
            );
            assert!(
                (ink - whole).abs() < 0.01 * whole,
                "{letter} {offset}: {ink} {whole}"
            );
        }
    }
}

/// CSS px of `letter` in the font and the size of [`text`].
fn width(letter: &str) -> f64 {
    let font = include_bytes!("../../../../renderer/fonts/NotoSans.ttf");
    let hash = "bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d";
    let font = fagent_text::Font::from_bytes(font, hash).unwrap();
    let font = font.with_face("FAgent Noto Sans", 700, "normal").unwrap();
    font.positioned_run(letter, 32.0, 0.0).unwrap().advance
}

/// Letters that meet where a path turns are one picture, which its opacity makes faint as a whole.
#[test]
fn letters_that_meet_are_as_faint_as_all_others() {
    // They stand inside of the circle.
    let path = along("M100 60A30 30 0 0 0 160 60", 0.0, [100.0, 60.0, 60.0, 30.0]);
    let look = |opacity: f64| json!({"fill":"#000000","opacity":opacity,"textPath":path});
    let solid = shown("along-meet", "MMMM", look(1.0));
    let faint = shown("along-meet-faint", "MMMM", look(0.5));
    let mut inked = 0;
    for ((x, y), p) in pixels(&solid) {
        let expected = 255 - (255 - p[0]) / 2;
        assert!(faint.at(x, y)[0].abs_diff(expected) <= 2, "{x}, {y}");
        inked += usize::from(p[0] == 0);
    }
    assert!(inked > 300, "{inked}");
}

/// A letter whose middle is before or after the path is not there, and all others are whole.
#[test]
fn what_is_not_on_the_path_is_not_drawn() {
    let ink = |offset: f64| {
        let path = along("M40 60h100", offset, [40.0, 60.0, 100.0, 0.0]);
        middle(&cpu(
            &sheet(
                vec![text("oooooooooo", 194.0, json!({"textPath":path}))],
                1.0,
            ),
            SIZE,
        ))
        .1
    };
    let one = middle(&cpu(&sheet(vec![text("o", 19.4, json!({}))], 1.0), SIZE)).1;
    let letters = |offset: f64| ink(offset) / one;
    for (offset, count) in [
        (0.0, 5.0),
        (8.0, 5.0),
        (16.0, 4.0),
        (-12.0, 5.0),
        (-43.0, 5.0),
        (91.0, 0.0),
        (-190.0, 0.0),
    ] {
        let near = match count {
            0.0 => ink(offset).is_nan() || ink(offset) == 0.0,
            count => (letters(offset) - count).abs() < 0.05,
        };
        assert!(near, "{offset}: {} letters", letters(offset));
    }
}

/// Every look along a curve: alike on both, cut like the whole, and no larger than it is taken for.
#[test]
fn a_curve_takes_every_look() {
    let wave = along(
        "M10 110C60 10 110 10 130 80S200 150 250 50",
        6.0,
        [10.0, 33.0, 240.0, 82.0],
    );
    for (name, look) in looks() {
        let mut look = look;
        look["textPath"] = wave.clone();
        // Most of the path is far out of the box.
        look["bounds"] = json!({"x":20,"y":20,"width":60,"height":24});
        let mut drawn = sheet(vec![text("Round & round (Åg)", 300.0, look)], 2.0);
        let size = (600, 400);
        let whole = both(&format!("along-curve-{name}"), &drawn, size, PARITY);
        let inked = pixels(&whole).filter(|(_, p)| *p != WHITE).count();
        assert!(inked > 8000, "{name}: {inked}");
        // In parts, each of which only draws what it needs to.
        for part in 0..8 {
            let view = Rect::new(
                75.0 * f64::from(part),
                0.0,
                75.0 * f64::from(part + 1),
                400.0,
            );
            drawn.options.viewport = Some(view);
            let seen = cpu(&drawn, size);
            for ((x, y), p) in pixels(&whole) {
                if view.contains((f64::from(x) + 0.5, f64::from(y) + 0.5)) {
                    assert!(near(seen.at(x, y), p, 3), "{name} {part}: {x}, {y}");
                }
            }
        }
        drawn.options.viewport = None;
        drawn.options.device_baselines = true;
        // Its baseline is on the path at every scale.
        let apart = whole.apart(&cpu(&drawn, size));
        assert_eq!(apart.beyond, 0, "{name}: {apart:?}");
    }
}

/// A path may have nothing in common with the box of its text.
#[test]
fn a_text_far_from_its_box_is_seen_and_cut_where_it_is() {
    let path = along(
        "M120 40C230 40 230 160 90 150",
        4.0,
        [90.0, 40.0, 113.0, 112.0],
    );
    // Nor with the place of its line without a path.
    let look =
        json!({"bounds":{"x":20,"y":20,"width":40,"height":20},"textPath":path,"parentId":"f"});
    let mut words = text("Far, far away", 20.0, look);
    words["lines"][0]["y"] = json!(15);
    let bounds = [10.0, 10.0, 230.5, 140.5];
    let frame = node(
        "f",
        None,
        "frame",
        bounds,
        json!({"fill":"#ffffff","clip":true}),
    );
    let mut all = sheet(vec![frame, words], 1.0);
    let whole = both("along-far", &all, SIZE, PARITY);
    let inked = |of: &Pixels, x: std::ops::Range<u32>, y: std::ops::Range<u32>| {
        pixels(of)
            .filter(|((a, b), p)| x.contains(a) && y.contains(b) && *p != WHITE)
            .count()
    };
    assert!(inked(&whole, 200..240, 40..150) > 500);
    assert_eq!(
        inked(&whole, 241..300, 0..200) + inked(&whole, 0..300, 151..200),
        0
    );
    all.options.direct = true;
    let direct = cpu(&all, SIZE);
    let apart = whole.apart(&direct);
    assert!(apart.most <= 4, "{apart:?}");
    all.options.viewport = Some(Rect::new(200.0, 40.0, 240.0, 150.0));
    let seen = cpu(&all, SIZE);
    assert_eq!(
        inked(&seen, 200..240, 40..150),
        inked(&direct, 200..240, 40..150)
    );
}

/// The same words are kept once for each path, offset and width around them.
#[test]
fn the_same_words_go_along_many_paths() {
    let line = |color: &str, width: f64| json!({"paint":color,"width":width,"align":"center"});
    let looks = [
        json!({"textPath":along("M10 30h200", 0.0, [10.0, 30.0, 200.0, 0.0])}),
        json!({"textPath":along("M10 30h200", 80.0, [10.0, 30.0, 200.0, 0.0])}),
        json!({"textPath":along("M10 100l200 40", 0.0, [10.0, 100.0, 200.0, 40.0])}),
        json!({"textPath":along("M0 8h20", 80.0, [0.0, 128.0, 260.0, 0.0])}),
        json!({"textPath":along("M0 8h20", 80.0, [0.0, 80.0, 200.0, 0.0])}),
    ];
    let mut looks = looks.to_vec();
    for look in &mut looks[3..] {
        look["textPath"]["viewBox"] = json!([0, 0, 20, 10]);
    }
    // The same path, smaller in a smaller box.
    looks[4]["bounds"] = json!({"x":80,"y":20,"width":200,"height":100});
    for (look, outline) in [(2, line("#ff0000", 1.0)), (3, line("#0000ff", 3.0))] {
        looks[look]["textStroke"] = outline;
    }
    let texts: Vec<Value> = looks
        .into_iter()
        .map(|look| text("abc", 60.0, look))
        .collect();
    let all = cpu(&sheet(texts.clone(), 1.0), SIZE);
    let mut inked = 0;
    for one in texts {
        let own = cpu(&sheet(vec![one], 1.0), SIZE);
        for ((x, y), p) in pixels(&own).filter(|(_, p)| *p != WHITE) {
            assert_eq!(all.at(x, y), p, "{x}, {y}");
            inked += 1;
        }
    }
    let whole = pixels(&all).filter(|(_, p)| *p != WHITE).count();
    assert!(whole == inked && inked > 2500, "{whole} {inked}");
}

/// Far away the bars are where the letters are.
#[test]
fn bars_follow_the_path() {
    let path = along(
        "M20 140A110 110 0 0 1 240 140",
        20.0,
        [20.0, 30.0, 220.0, 110.0],
    );
    let look = json!({"textPath":path,"fill":"#000000"});
    let mut drawn = sheet(vec![text("nnnnnnnnnnnnnn", 290.0, look)], 1.0);
    let letters = both("along-letters", &drawn, SIZE, PARITY);
    drawn.options.greek_below_px = 100.0;
    let bars = both("along-bars", &drawn, SIZE, PARITY);
    let (at, _) = middle(&letters);
    let (bar, ink) = middle(&bars);
    assert!((at - bar).hypot() < 4.0, "{at:?} {bar:?}");
    // 40 % of the x-height all along.
    assert!(
        (ink - 0.4 * 0.55 * 32.0 * 290.0).abs() < 0.12 * ink,
        "{ink}"
    );
    let dark = pixels(&letters).filter(|(_, p)| p[0] < 40);
    let (dark, under): (Vec<_>, Vec<_>) = dark
        .map(|((x, y), _)| ((x, y), bars.at(x, y) != WHITE))
        .unzip();
    let share = under.iter().filter(|under| **under).count() as f64 / dark.len() as f64;
    assert!(share > 0.93, "{share}");
}
