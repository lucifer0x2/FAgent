//! OpenType features, axes of a variable font, and every look of an underline (Task 65, P6). Lines
//! come from the measurer that layouts use, so what is drawn is held against what was measured.
use crate::support::{both, cpu, node, patched, Drawn, Pixels, PARITY};
use crate::text::near;
use fagent_paint_vello::vello_common::kurbo::Rect;
use fagent_text::{Font, FontSet, MeasureRequest, TextLine};
use serde_json::{json, Value};
use std::sync::OnceLock;

const SIZE: (u16, u16) = (300, 120);
const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const RED: [u8; 4] = [255, 0, 0, 255];

/// Bytes by the IDs that `support::add_fonts` gives them.
fn fonts() -> &'static FontSet {
    static FONTS: OnceLock<FontSet> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut set = FontSet::new();
        for (id, bytes) in patched() {
            let font = Font::from_bytes(&bytes, &hash(&bytes)).unwrap();
            set.insert(id, font.with_face(id, 400, "normal").unwrap())
                .unwrap();
        }
        set
    })
}

fn hash(bytes: &[u8]) -> String {
    use sha2::Digest;
    format!("{:x}", sha2::Sha256::digest(bytes))
}

/// What a layout measures for a text with the fields of `look`, which may ask for gaps with
/// `inkBand`.
fn measured(words: &str, look: &Value) -> Vec<TextLine> {
    let id = look["fontId"].as_str().unwrap();
    let mut request = json!({"key":"","text":words,"fontId":id,"fontHash":fonts().get(id).unwrap().hash(),
        "family":id,"weight":400,"style":"normal","width":null});
    let known = [
        "fontSize",
        "lineHeight",
        "letterSpacing",
        "fontFeatures",
        "fontVariations",
        "inkBand",
    ];
    for key in known {
        if let Some(value) = look.get(key) {
            request[key] = value.clone();
        }
    }
    let request: MeasureRequest = serde_json::from_value(request).unwrap();
    fonts().measure(&request).unwrap().lines
}

/// A text of 40 px with the top left of its box at `at`.
fn text(id: &str, at: [f64; 2], words: &str, look: Value) -> Value {
    let mut all = json!({"fontId":"digits","fontSize":40,"lineHeight":48,"fill":"#000000"});
    let look = look.as_object().unwrap().clone();
    all.as_object_mut().unwrap().extend(look);
    all["lines"] = json!(measured(words, &all));
    let width = all["lines"].as_array().unwrap().iter();
    let width = width
        .map(|line| line["width"].as_f64().unwrap())
        .fold(0.0, f64::max);
    node(id, None, "text", [at[0], at[1], width, 48.0], all)
}

/// `nodes` on a white sheet.
fn drawn(nodes: Vec<Value>, scale: f64) -> Drawn {
    let all = [0.0, 0.0, 4000.0, 4000.0];
    let ground = node("ground", None, "rectangle", all, json!({"fill":"#ffffff"}));
    let mut drawn = Drawn::new([vec![ground], nodes].concat());
    drawn.scale = scale;
    drawn
}

fn line(words: &str, look: Value) -> Drawn {
    drawn(vec![text("t", [20.0, 20.0], words, look)], 1.0)
}

fn count(of: &Pixels, color: [u8; 4]) -> usize {
    let all = of.rgba.as_chunks::<4>().0.iter();
    all.filter(|p| **p == color).count()
}

/// Left, top, right and bottom of what is not white, in pixels.
fn ink(of: &Pixels) -> [u32; 4] {
    let mut ink = [u32::MAX, u32::MAX, 0, 0];
    for (y, x) in (0..of.height).flat_map(|y| (0..of.width).map(move |x| (y, x))) {
        if of.at(x, y).iter().any(|v| *v < 128) {
            ink = [
                ink[0].min(x),
                ink[1].min(y),
                ink[2].max(x + 1),
                ink[3].max(y + 1),
            ];
        }
    }
    ink
}

/// Whether column `x` has anything but white between two rows.
fn covers(of: &Pixels, x: u32, rows: std::ops::Range<u32>) -> bool {
    rows.into_iter().any(|y| of.at(x, y) != WHITE)
}

/// The ink on the screen is where the layout says, for every way to set the text.
#[test]
fn what_is_drawn_is_as_wide_as_what_was_measured() {
    let mut widths = Vec::new();
    for (i, look) in [
        json!({}),
        json!({"fontFeatures":{"tnum":1}}),
        json!({"fontFeatures":{"smcp":1}}),
        json!({"fontFeatures":{"onum":1,"tnum":1},"letterSpacing":2}),
        json!({"fontId":"graded","fontVariations":{"wdth":62.5}}),
        json!({"fontId":"graded","fontVariations":{"wdth":80}}),
        json!({"fontId":"graded","fontVariations":{"GRAD":100}}),
        json!({"fontId":"graded","fontVariations":{"GRAD":900}}),
        json!({"fontId":"graded","fontVariations":{"GRAD":700,"wdth":70},"fontFeatures":{"frac":1}}),
    ]
    .into_iter()
    .enumerate()
    {
        const SCALE: f64 = 2.0;
        let node = text("t", [10.0, 2.0], "Hamburg 117", look.clone());
        let line = node["lines"][0].clone();
        let mut one = drawn(vec![node], SCALE);
        let shown = both(&format!("type-width-{i}"), &one, (600, 120), PARITY);
        let [left, top, right, bottom] = ink(&shown).map(|v| f64::from(v) / SCALE);
        let bounds = |key: &str| line["inkBounds"][key].as_f64().unwrap();
        let (x, y) = (10.0 + bounds("x"), 2.0 + line["y"].as_f64().unwrap() + bounds("y"));
        let expected = [x, y, x + bounds("width"), y + bounds("height")];
        for (shown, expected) in [left, top, right, bottom].into_iter().zip(expected) {
            assert!((shown - expected).abs() < 0.8, "{look}: {shown} and {expected}");
        }
        widths.push(line["width"].as_f64().unwrap());
        // It is not culled where it is seen.
        one.options.viewport = Some(Rect::new(0.0, 0.0, 600.0, 120.0));
        assert_eq!(cpu(&one, (600, 120)).rgba, shown.rgba);
    }
    widths.sort_by(f64::total_cmp);
    widths.dedup();
    assert_eq!(widths.len(), 9, "each is another width: {widths:?}");
}

/// Columns of numbers line up, which is what `tnum` is for.
#[test]
fn tabular_digits_line_up() {
    let bars = |look: Value| {
        let shown = both("type-tnum", &line("1711|\n8088|", look), (300, 130), PARITY);
        // The bar is the last ink of each line.
        [20..60, 70..110].map(|rows| {
            let lit = (0..300).filter(|x| covers(&shown, *x, rows.clone()));
            lit.max().unwrap()
        })
    };
    let [ones, eights] = bars(json!({"fontFeatures":{"tnum":1}}));
    assert_eq!(ones, eights);
    let [ones, eights] = bars(json!({}));
    assert!(ones + 10 < eights, "{ones} {eights}");
}

/// Texts that differ in this alone, in one picture and drawn again, do not take each other's glyphs.
#[test]
fn a_text_with_features_has_a_shape_of_its_own() {
    let ring = json!({"paint":"#ff0000","width":2,"align":"outside"});
    let looks = [
        json!({}),
        json!({"fontFeatures":{"smcp":1}}),
        json!({"fontId":"graded"}),
        json!({"fontId":"graded","fontVariations":{"wdth":62.5}}),
        json!({"fontId":"graded","fontVariations":{"wdth":62.5},"fontFeatures":{"smcp":1}}),
        json!({}),
        // Lines along the outlines are kept as well.
        json!({"fontId":"graded","textStroke":ring}),
        json!({"fontId":"graded","textStroke":ring,"fontVariations":{"wdth":62.5}}),
        json!({"fontId":"graded","textStroke":ring,"fontVariations":{"GRAD":900}}),
    ];
    let at = |i: usize| [10.0, 50.0 * i as f64];
    let of = |i: usize| text(&i.to_string(), at(i), "office", looks[i].clone());
    let all = both(
        "type-apart",
        &drawn((0..9).map(of).collect(), 1.0),
        (200, 450),
        PARITY,
    );
    for i in 0..9 {
        let alone = cpu(&drawn(vec![of(i)], 1.0), (200, 450));
        for (x, y) in (0..200).flat_map(|x| (0..50).map(move |y| (x, 50 * i as u32 + y))) {
            assert_eq!(all.at(x, y), alone.at(x, y), "{i} at {x}, {y}");
        }
    }
}

fn under(look: Value) -> Value {
    let mut d = json!({"line":"underline","offset":5,"thickness":4,"color":"#ff0000"});
    d.as_object_mut()
        .unwrap()
        .extend(look.as_object().unwrap().clone());
    json!({"decoration":d})
}

/// The baseline is at 59 of the sheet: the line of 48 px begins at 20, and what is over it are the 43
/// px of ascent less the 4 that ascent and descent stick out of the line.
const TOP: u32 = 59 + 5;

#[test]
fn each_style_draws_its_marks() {
    let shown = |style: &str, more: Value| {
        let mut look = under(json!({ "style": style }));
        let fields = look["decoration"].as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        // Nothing of these letters is below the baseline.
        both(
            &format!("type-{style}"),
            &line("Hamburn", look),
            SIZE,
            PARITY,
        )
    };
    // Ends of dashes lie between pixels: the green that is missing is what they cover.
    let row = |of: &Pixels, y: u32| {
        let green: usize = (0..300).map(|x| usize::from(255 - of.at(x, y)[1])).sum();
        (green + 127) / 255
    };
    let width = measured(
        "Hamburn",
        &json!({"fontId":"digits","fontSize":40,"lineHeight":48}),
    );
    let width = width[0].width as usize;

    let double = shown("double", json!({}));
    let rows = [TOP - 1, TOP, TOP + 3, TOP + 4, TOP + 5, TOP + 8, TOP + 9];
    assert_eq!(
        rows.map(|y| row(&double, y)),
        [0, width, width, 0, width, width, 0]
    );

    let dashed = shown("dashed", json!({}));
    let on = row(&dashed, TOP);
    // Two parts of three, and one more dash than gaps.
    assert!(
        (0.66..0.72).contains(&(on as f64 / width as f64)),
        "{on} of {width}"
    );
    assert_eq!((row(&dashed, TOP), row(&dashed, TOP + 4)), (on, 0));
    assert_eq!(dashed.at(20, TOP), RED);

    let square = shown("dotted", json!({"thickness":2}));
    assert!((0.45..0.55).contains(&(row(&square, TOP) as f64 / width as f64)));
    let round = shown("dotted", json!({"thickness":10}));
    assert_eq!(round.at(20, TOP), WHITE, "the corner of a round dot");
    assert_eq!([round.at(25, TOP + 5), round.at(21, TOP + 5)], [RED; 2]);

    let wavy = shown("wavy", json!({}));
    // The middle of the wave is 5½ px below the top; it goes 3.9 + 2 px up and down from there.
    for (y, any) in [
        (TOP - 2, false),
        (TOP + 1, true),
        (TOP + 10, true),
        (TOP + 12, false),
    ] {
        assert_eq!(
            (20..20 + width as u32).any(|x| wavy.at(x, y) != WHITE),
            any,
            "{y}"
        );
    }
    // Its first quarter is low, and its third one high. A wave is 19 px long.
    assert_eq!([wavy.at(24, TOP + 9), wavy.at(34, TOP + 2)], [RED; 2]);
    assert_eq!([wavy.at(24, TOP + 2), wavy.at(34, TOP + 9)], [WHITE; 2]);
}

#[test]
fn a_line_makes_room_for_ink() {
    let look = |skip: bool, style: &str| {
        let mut look = under(json!({ "style": style }));
        look["fontId"] = json!("digits");
        if skip {
            look["inkBand"] = json!({"top":5.5,"bottom":8.5,"reach":4});
        }
        look
    };
    for style in ["double", "dotted", "dashed", "wavy"] {
        let words = "nagging";
        let whole = both("type-whole", &line(words, look(false, style)), SIZE, PARITY);
        let skipped = both(
            &format!("type-skip-{style}"),
            &line(words, look(true, style)),
            SIZE,
            PARITY,
        );
        assert!(
            count(&skipped, RED) * 10 < count(&whole, RED) * 8,
            "{style}"
        );
        // Where the line passes the glyphs nothing of it is within 3 px of them.
        let plain = cpu(&line(words, json!({})), SIZE);
        for (x, y) in (20..200).flat_map(|x| (TOP..TOP + 4).map(move |y| (x, y))) {
            if plain.at(x, y) == BLACK {
                for x in x - 3..x + 4 {
                    let [r, g, ..] = skipped.at(x, y);
                    assert!(r.abs_diff(g) < 16, "{style} at {x}, {y}");
                }
            }
        }
    }
}

/// An underline is behind the glyphs, a strike-through before them.
#[test]
fn a_color_of_its_own_shows_the_order() {
    let at = |line: &str, offset: f64| {
        let look = under(json!({"line":line,"offset":offset,"thickness":6}));
        both("type-order", &self::line("Hill", look), SIZE, PARITY)
    };
    let plain = cpu(&line("Hill", json!({})), SIZE);
    // Through the stems.
    let black = (0..300).find(|x| plain.at(*x, 45) == BLACK).unwrap();
    assert_eq!(at("underline", -15.0).at(black, 45), BLACK);
    assert_eq!(at("line-through", -15.0).at(black, 45), RED);
    // A text of which nothing is seen keeps its line.
    let mut hidden = under(json!({}));
    hidden["fill"] = json!("transparent");
    let shown = both("type-hidden", &line("Hill", hidden), SIZE, PARITY);
    assert!(count(&shown, RED) > 200 && count(&shown, BLACK) == 0);
}

/// Paints, outlines and shadows of a text take its line along.
#[test]
fn a_dressed_text_dresses_its_line() {
    let sweep = json!({"type":"linear","angle":90,"stops":[[0,"#ff0000"],[1,"#0000ff"]]});
    let look = |color: Value| {
        let mut look = under(json!({"style":"wavy","thickness":5}));
        look["fill"] = sweep.clone();
        look["decoration"]["color"] = color;
        look["textShadow"] = json!([{"x":0,"y":30,"color":"#00aa00"}]);
        look
    };
    let painted = both(
        "type-dressed",
        &line("Hamburn", look(Value::Null)),
        SIZE,
        PARITY,
    );
    let ends = [22..40, 170..190].map(|xs: std::ops::Range<u32>| {
        let mut colors = xs.flat_map(|x| (TOP..TOP + 12).map(move |y| (x, y)));
        colors.find_map(|(x, y)| {
            let p = painted.at(x, y);
            (p[1] < 8).then_some(p)
        })
    });
    let [Some(left), Some(right)] = ends else {
        panic!("{ends:?}");
    };
    assert!(left[0] > 200 && right[2] > 200, "{left:?} {right:?}");
    let own = both(
        "type-dressed-own",
        &line("Hamburn", look(json!("#ffcc00"))),
        SIZE,
        PARITY,
    );
    assert!(count(&own, [255, 204, 0, 255]) > 200);
    for shown in [&painted, &own] {
        // Its shadow is a wave too, 30 px below.
        let green = (20..200).filter(|x| shown.at(*x, TOP + 30 + 9) == [0, 170, 0, 255]);
        assert!((30..150).contains(&green.count()));
    }
}

/// All of it on a board of clipping cards, with fewer layers as well, in part, and at two scales.
#[test]
fn a_board_and_an_export_look_alike() {
    let mut nodes = Vec::new();
    for (i, style) in ["solid", "double", "dotted", "dashed", "wavy"]
        .into_iter()
        .enumerate()
    {
        let y = 48.0 * i as f64;
        let card = json!({"fill":"#e8edf5","clip":true,"radius":12});
        nodes.push(node(
            &format!("c{i}"),
            None,
            "frame",
            [10.0, y + 4.0, 200.0, 44.0],
            card,
        ));
        let mut look = under(json!({"thickness":5,"color":"#e11d4899"}));
        if style != "solid" {
            look["decoration"]["style"] = json!(style);
        }
        look["fontId"] = json!("graded");
        look["fontVariations"] = json!({"wdth":70});
        look["opacity"] = json!(0.8);
        // The end of the line is cut, and so is the lower part of a wave.
        let mut text = text(&format!("t{i}"), [100.0, y + 1.0], "jagged edge", look);
        text["parentId"] = json!(format!("c{i}"));
        nodes.push(text);
    }
    for scale in [1.0, 1.5] {
        let size = ((300.0 * scale) as u16, (240.0 * scale) as u16);
        let with = |direct: bool, viewport: Option<Rect>| {
            let mut drawn = drawn(nodes.clone(), scale);
            drawn.options.direct = direct;
            drawn.options.viewport = viewport;
            drawn
        };
        let name = format!("type-board-{scale}");
        let layered = both(&name, &with(false, None), size, PARITY);
        let direct = both(&format!("{name}-direct"), &with(true, None), size, PARITY);
        let apart = layered.apart(&direct);
        assert!(apart.most <= 8, "{scale}: {apart:?}");
        let view = Rect::new(120.0, 60.0, 260.0, 200.0);
        let culled = cpu(&with(false, Some(view)), size);
        for (x, y) in (120..260).flat_map(|x| (60..200).map(move |y| (x, y))) {
            assert_eq!(culled.at(x, y), layered.at(x, y), "{x}, {y}");
        }
    }
}

/// Only the line of this text leaves the card, which holds all the room that its glyphs may take: the
/// card has to cut it also where layers are saved.
#[test]
fn a_far_line_is_cut_by_its_card() {
    let look = under(json!({"offset":54,"thickness":10}));
    // Its baseline is at 128.
    let mut text = text("t", [60.0, 89.0], "jag", look);
    text["parentId"] = json!("card");
    let look = json!({"fill":"#e8edf5","clip":true});
    let card = node("card", None, "frame", [0.0, 0.0, 290.0, 189.0], look);
    for direct in [false, true] {
        let mut all = drawn(vec![card.clone(), text.clone()], 1.0);
        all.options.direct = direct;
        let shown = both("type-cut", &all, (300, 220), PARITY);
        let red = |y: u32| (60..130).filter(|x| shown.at(*x, y) == RED).count();
        assert!(red(183) > 50 && red(188) > 50, "{direct}");
        assert_eq!((red(189), red(191)), (0, 0), "{direct}");
    }
}

/// A line far from its text is there when the text is out of view, and the other way round.
#[test]
fn culling_counts_a_line_that_is_far_away() {
    for (offset, y, shows) in [
        (150.0, -140.0, true),
        (150.0, -260.0, false),
        (-150.0, 200.0, true),
    ] {
        for style in ["dashed", "wavy"] {
            let look = under(json!({"offset":offset,"thickness":10,"style":style}));
            let mut all = drawn(vec![text("t", [20.0, y], "Far", look)], 1.0);
            let shown = cpu(&all, SIZE);
            assert_eq!(count(&shown, RED) > 100, shows, "{offset} {style}");
            all.options.viewport = Some(Rect::new(0.0, 0.0, 300.0, 120.0));
            assert_eq!(cpu(&all, SIZE).rgba, shown.rgba, "{offset} {style}");
        }
    }
}

/// Of a text of many lines only those have marks that are seen, or whose shadows are.
#[test]
fn a_part_of_a_long_text_has_all_marks_that_are_seen_in_it() {
    let dress = json!({
        "fill":{"type":"linear","angle":90,"stops":[[0,"#ff0000"],[1,"#0000ff"]]},
        "textStroke":{"paint":"#00aaff","width":1,"align":"outside"},
        "textShadow":[{"x":0,"y":110,"color":"#00aa00"},{"x":40,"y":-90,"blur":12,"color":"#aa00aa"}],
    });
    for (color, turn) in [
        (Value::Null, 0),
        (json!("#ffcc00"), 0),
        (json!("#ffcc00"), 25),
    ] {
        let mut look = under(json!({"style":"wavy","thickness":5,"color":color}));
        let dress = dress.as_object().unwrap().clone();
        look.as_object_mut().unwrap().extend(dress);
        if turn != 0 {
            look["rotate"] = json!(turn);
        }
        let words = "one\ntwo\nthree\nfour\nfive\nsix";
        let mut all = drawn(vec![text("t", [110.0, 20.0], words, look)], 1.0);
        assert_eq!(all.scene.nodes[1].lines.len(), 6);
        let size = (300, 400);
        let whole = cpu(&all, size);
        for part in 0..10 {
            let rows = 40 * part..40 * (part + 1);
            let view = Rect::new(0.0, rows.start.into(), 300.0, rows.end.into());
            all.options.viewport = Some(view);
            let seen = cpu(&all, size);
            for (x, y) in rows.flat_map(|y| (0..300).map(move |x| (x, y))) {
                let (a, b) = (seen.at(x, y), whole.at(x, y));
                assert!(near(a, b, 3), "{turn} {part}: {x}, {y}: {a:?} {b:?}");
            }
        }
    }
}

/// Everything there is, to look at (`FAGENT_PICTURES`), at 1x and three times as large.
#[test]
fn sheet() {
    let small = |more: Value| {
        let mut look = json!({"fontSize":16,"lineHeight":24,"fill":"#1f2a44"});
        look.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        look
    };
    let large = |more: Value| {
        let mut look = small(more);
        look["fontSize"] = json!(26);
        look
    };
    let mut nodes = Vec::new();
    let mut put = |at: [f64; 2], words: &str, look: Value| {
        nodes.push(text(&nodes.len().to_string(), at, words, look));
    };
    for (i, (words, look)) in [
        ("1,117.11\n8,880.88", json!({})),
        ("1,117.11\n8,880.88", json!({"fontFeatures":{"tnum":1}})),
        ("ffi office 0", json!({})),
        ("ffi office 0", json!({"fontFeatures":{"liga":0,"zero":1}})),
        (
            "Small Caps 123",
            json!({"fontFeatures":{"smcp":1,"onum":1}}),
        ),
        ("Agency", json!({"fontId":"graded"})),
        (
            "Agency",
            json!({"fontId":"graded","fontVariations":{"wdth":62.5}}),
        ),
        (
            "Agency",
            json!({"fontId":"graded","fontVariations":{"GRAD":900}}),
        ),
        (
            "Agency",
            json!({"fontId":"graded","fontVariations":{"GRAD":900,"wdth":62.5}}),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        put(
            [12.0 + 180.0 * (i % 5) as f64, 8.0 + 56.0 * (i / 5) as f64],
            words,
            large(look),
        );
    }
    for (i, style) in ["solid", "double", "dotted", "dashed", "wavy"]
        .into_iter()
        .enumerate()
    {
        let x = 12.0 + 180.0 * i as f64;
        let look = |of: &dyn Fn(Value) -> Value, thickness: f64, skip: bool, line: &str| {
            let offset = if line == "underline" {
                (thickness / 2.0).ceil()
            } else {
                -9.0
            };
            let mut d =
                json!({"line":line,"offset":offset,"thickness":thickness,"color":"#e11d48"});
            if style != "solid" {
                d["style"] = json!(style);
            }
            let mut look = of(json!({}));
            if skip {
                let parsed: fagent_layout::SceneDecoration =
                    serde_json::from_value(d.clone()).unwrap();
                let (top, bottom) = parsed.covers();
                let [top, bottom] = [top + 0.5, bottom - 0.5].map(f64::from).map(|v| v + offset);
                look["inkBand"] = json!({"top":top,"bottom":bottom,"reach":thickness});
            }
            look["decoration"] = d;
            look
        };
        let words = "Typography jig";
        put([x, 120.0], words, look(&small, 1.0, false, "underline"));
        put([x, 148.0], words, look(&small, 2.0, true, "underline"));
        put([x, 180.0], words, look(&large, 3.0, false, "underline"));
        put([x, 222.0], words, look(&large, 3.0, true, "underline"));
        put([x, 264.0], words, look(&large, 6.0, true, "underline"));
        put([x, 306.0], words, look(&large, 2.0, false, "line-through"));
    }
    both("type-sheet", &drawn(nodes.clone(), 1.0), (920, 350), PARITY);
    both("type-sheet-large", &drawn(nodes, 3.0), (2760, 1050), PARITY);
}
