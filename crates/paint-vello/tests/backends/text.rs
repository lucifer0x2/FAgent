//! Paints, outlines and shadows of a text, and strokes with a paint (Task 65, P3). The font is a
//! variable one, whose glyphs overlap themselves.
use crate::support::{both, cpu, node, Drawn, Pixels, PARITY};
use fagent_paint_vello::vello_common::kurbo::Rect;
use serde_json::{json, Value};

const SIZE: (u16, u16) = (300, 120);
const GROUND: [u8; 4] = [255, 255, 255, 255];

/// A text of 40 px lines, the first with its baseline at `y`; its box is 260 px wide.
fn text(id: &str, parent: Option<&str>, [x, y]: [f64; 2], lines: &[&str], look: Value) -> Value {
    let lines: Vec<_> = (lines.iter().enumerate())
        .map(|(i, line)| json!({"text":line,"x":0,"y":40 + 48 * i,"width":22 * line.len()}))
        .collect();
    let bounds = [x, y - 40.0, 260.0, 48.0 * lines.len() as f64];
    let mut n = node(id, parent, "text", bounds, json!({"fill":"#1f2a44"}));
    let base = json!({"fontId":"bold","fontSize":40,"lineHeight":48,"lines":lines});
    for part in [base, look] {
        let part = part.as_object().unwrap().clone();
        n.as_object_mut().unwrap().extend(part);
    }
    n
}

/// `nodes` on a white sheet.
fn drawn(nodes: Vec<Value>, scale: f64) -> Drawn {
    let ground = json!({"fill":"#ffffff"});
    let ground = node(
        "ground",
        None,
        "rectangle",
        [0.0, 0.0, 4000.0, 4000.0],
        ground,
    );
    let mut drawn = Drawn::new([vec![ground], nodes].concat());
    drawn.scale = scale;
    drawn.assets.push(halves());
    drawn
}

fn line(words: &str, look: Value) -> Drawn {
    drawn(vec![text("t", None, [20.0, 70.0], &[words], look)], 1.0)
}

/// Red beside blue, 20 × 10.
pub fn halves() -> (&'static str, u32, u32, Vec<u8>) {
    let of = |x: u32| {
        if x < 10 {
            [255, 0, 0, 255]
        } else {
            [0, 0, 255, 255]
        }
    };
    (
        "halves",
        20,
        10,
        (0..200).flat_map(|i| of(i % 20)).collect(),
    )
}

fn sweep(colors: [&str; 2]) -> Value {
    json!({"type":"linear","angle":90,"stops":[[0,colors[0]],[1,colors[1]]]})
}

fn ring(paint: Value, width: f64, align: &str) -> Value {
    json!({"paint":paint,"width":width,"align":align})
}

fn under() -> Value {
    json!({"line":"underline","offset":4,"thickness":4})
}

/// Every pixel, with its place.
pub fn pixels(of: &Pixels) -> impl Iterator<Item = ((u32, u32), [u8; 4])> + '_ {
    (0..of.height).flat_map(move |y| (0..of.width).map(move |x| ((x, y), of.at(x, y))))
}

pub fn near(a: [u8; 4], b: [u8; 4], most: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= most)
}

/// How many pixels are `color`.
fn count(of: &Pixels, color: [u8; 4]) -> usize {
    pixels(of).filter(|(_, p)| near(*p, color, 2)).count()
}

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];

/// `gradient` as a box of the text's bounds shows it, wherever the text is wholly inked.
#[test]
fn a_fill_runs_over_the_box_of_the_text() {
    let fills = [
        sweep(["#ff0000", "#0000ff"]),
        json!({"type":"radial","center":[0.3,0.5],"radius":[90,40],"angle":20,"stops":[[0,"#fc0"],[1,"#07f"]]}),
        json!({"type":"conic","center":[0.4,0.5],"stops":[[0,"#fc0"],[0.5,"#07f"],[1,"#fc0"]]}),
        json!({"type":"diamond","center":[0.3,0.4],"radius":[90,40],"stops":[[0,"#fc0"],[1,"#07f"]]}),
        json!({"type":"image","assetId":"halves","fit":"fit"}),
        json!({"type":"image","assetId":"halves","fit":"tile","scale":0.9}),
    ];
    for (i, fill) in fills.into_iter().enumerate() {
        let look = json!({"fill":fill,"decoration":under()});
        let shown = both(
            &format!("text-fill-{i}"),
            &line("Hamburg gy", look),
            SIZE,
            PARITY,
        );
        let solid = cpu(
            &line("Hamburg gy", json!({"fill":"#000000","decoration":under()})),
            SIZE,
        );
        let boxed = node(
            "b",
            None,
            "rectangle",
            [20.0, 30.0, 260.0, 48.0],
            json!({"fill":fill}),
        );
        let boxed = cpu(&drawn(vec![boxed], 1.0), SIZE);
        let (mut inside, mut colors) = (0, std::collections::BTreeSet::new());
        for ((x, y), p) in pixels(&shown) {
            let ink = solid.at(x, y);
            if ink == GROUND {
                assert_eq!(p, GROUND, "{fill} at {x}, {y}");
            } else if ink == [0, 0, 0, 255] && (31..77).contains(&y) {
                assert!(near(p, boxed.at(x, y), 3), "{fill} at {x}, {y}: {p:?}");
                inside += 1;
                colors.insert([p[0] / 32, p[2] / 32]);
            }
        }
        assert!(
            inside > 2500 && colors.len() > 1,
            "{fill}: {inside}, {colors:?}"
        );
    }
}

#[test]
fn an_outline_outside_leaves_the_glyphs_as_they_were() {
    let words = "Çenter MWÅ g";
    let plain = cpu(&line(words, json!({"fill":"#ff0000"})), SIZE);
    for (paint, align) in [
        (json!("#00ff00"), "outside"),
        (sweep(["#0f0", "#0f0"]), "outside"),
    ] {
        let look = json!({"fill":"#ff0000","textStroke":ring(paint, 3.0, align)});
        let shown = both("text-outside", &line(words, look), SIZE, PARITY);
        for ((x, y), p) in pixels(&shown) {
            // The ground has as much red as the fill, the outline none.
            let ink = 255 - plain.at(x, y)[1];
            assert!(p[0] >= ink.saturating_sub(1), "{x}, {y}: {p:?} for {ink}");
            if p[2] == 0 {
                assert!(p[0].abs_diff(ink) <= 2, "{x}, {y}: {p:?} for {ink}");
            }
        }
        let ring = count(&shown, GREEN);
        assert!(ring > 1500, "{ring}");
        // Beside the stem of the first letters there are 3 px of it, and then none.
        let reach = (0..300)
            .filter(|&x| shown.at(x, 60) != GROUND)
            .min()
            .unwrap();
        let before = (0..300)
            .filter(|&x| plain.at(x, 60) != GROUND)
            .min()
            .unwrap();
        assert!((2..=4).contains(&(before - reach)), "{reach} {before}");
    }
}

/// Letters whose contours overlap have no line where they do.
#[test]
fn an_outline_follows_the_edge_of_what_a_glyph_covers() {
    for align in ["outside", "center", "inside"] {
        for fill in ["#ff0000", "#ff000040"] {
            let look = json!({"fill":fill,"textStroke":ring(json!("#00ff00"), 1.0, align)});
            let mut drawn = line("ÇÅę", look);
            drawn.scale = 4.0;
            let size = (600, 420);
            let shown = both(&format!("text-edge-{align}-{fill}"), &drawn, size, PARITY);
            let mut plain = line("ÇÅę", json!({"fill":"#000000"}));
            plain.scale = 4.0;
            let plain = cpu(&plain, size);
            // The line is 4 device px wide. Further inside there is nothing of it, nor outside.
            let covered = |x: u32, y: u32| plain.at(x, y)[0] < 128;
            let all = |x: u32, y: u32, is: bool| {
                let around = (y - 6..=y + 6).flat_map(|y| (x - 6..=x + 6).map(move |x| (x, y)));
                around.into_iter().all(|(x, y)| covered(x, y) == is)
            };
            let own = [255, 0, 0, 255].map(|v| if fill.len() == 7 || v == 255 { v } else { 191 });
            let (mut inside, mut beyond, mut lines) = (0, 0, [0, 0]);
            for (x, y) in (90..400).flat_map(|y| (60..590).map(move |x| (x, y))) {
                let p = shown.at(x, y);
                if all(x, y, true) {
                    inside += 1;
                    lines[0] += usize::from(!near(p, own, 1));
                } else if all(x, y, false) {
                    beyond += 1;
                    lines[1] += usize::from(p != GROUND);
                }
            }
            println!("{align} {fill}: {lines:?} of {inside}, {beyond}");
            // Only corners are mitered further than that.
            assert!(
                lines[0] * 200 < inside && lines[1] * 200 < beyond,
                "{lines:?}"
            );
            assert!(inside > 500 && beyond > 10_000, "{inside} {beyond}");
        }
    }
}

/// Under a fill that lets something through there is no outline, and none of the ground shows
/// between the two.
#[test]
fn an_outline_and_a_translucent_fill_meet_without_a_seam() {
    let look =
        |fill: &str| json!({"fill":fill,"textStroke":ring(json!("#ff0000"), 4.0, "outside")});
    // Both in one color: only the alpha of the fill differs from pixel to pixel.
    let shown = both("text-seam", &line("HE Il", look("#ff000080")), SIZE, PARITY);
    let plain = cpu(&line("HE Il", json!({"fill":"#ff000080"})), SIZE);
    for ((x, y), p) in pixels(&plain) {
        if p != GROUND {
            // Between the fill's own strength and all of the outline, never less.
            assert!(shown.at(x, y)[1] <= p[1].min(129), "{x}, {y}");
        }
        if near(p, [255, 127, 127, 255], 1) {
            assert!(near(shown.at(x, y), p, 2), "{x}, {y}: {:?}", shown.at(x, y));
        }
    }
    let hollow = both(
        "text-hollow",
        &line("HE Il", look("transparent")),
        SIZE,
        PARITY,
    );
    let solid = cpu(&line("HE Il", json!({"fill":"#000000"})), SIZE);
    for ((x, y), p) in pixels(&solid) {
        if p == [0, 0, 0, 255] {
            assert!(near(hollow.at(x, y), GROUND, 1), "{x}, {y}");
        }
    }
    let ring = count(&hollow, RED);
    assert!(ring > 1000, "{ring}");
    // A fill that lets next to nothing through: no line of the ground is left around it.
    let nearly = both(
        "text-nearly",
        &line("SÅ Il", look("#ff0000fd")),
        SIZE,
        PARITY,
    );
    let whole = cpu(&line("SÅ Il", look("#ff0000")), SIZE);
    for ((x, y), p) in pixels(&whole) {
        if p == RED {
            assert!(
                near(nearly.at(x, y), RED, 5),
                "{x}, {y}: {:?}",
                nearly.at(x, y)
            );
        }
    }
}

/// Neither the ground nor the next letter has a part of it.
#[test]
fn an_outline_inside_stays_in_its_glyph() {
    let plain = cpu(&line("SWÅg", json!({"fill":"#ff0000"})), SIZE);
    let own = json!({"fill":"#ff0000","textStroke":ring(json!("#ff0000"), 2.0, "inside")});
    let shown = both("text-inside", &line("SWÅg", own), SIZE, PARITY);
    for ((x, y), p) in pixels(&plain) {
        // The line and the fill both have a part of a pixel at the edge.
        let more = i32::from(p[1]) - i32::from(shown.at(x, y)[1]);
        assert!((-1..=65).contains(&more), "{x}, {y}: {more} more");
        assert!(p != GROUND || shown.at(x, y) == GROUND, "{x}, {y}");
    }
    let own = json!({"fill":"#0000ff","textStroke":ring(json!("#ff0000"), 2.0, "inside")});
    let ring = count(&cpu(&line("SWÅg", own), SIZE), RED);
    assert!(ring > 300, "{ring}");
}

/// The lines of neighbors are one, also when something is seen through them.
#[test]
fn a_translucent_outline_is_even() {
    for paint in [json!("#ff000080"), sweep(["#ff000080", "#ff000080"])] {
        let look = json!({"fill":"#0000ff","textStroke":ring(paint, 6.0, "outside")});
        let shown = both("text-even", &line("WAVE will", look), SIZE, PARITY);
        let half = [255, 127, 127, 255];
        assert!(count(&shown, half) > 3000);
        for ((x, y), p) in pixels(&shown) {
            // Darker only where the fill has a part of the pixel.
            assert!(p[1] >= 125 || p[2] > p[1] + 2, "{x}, {y}: {p:?}");
        }
    }
}

#[test]
fn a_shadow_lies_under_the_text_and_takes_in_its_outline() {
    let hard = json!([{"x":6,"y":5,"color":"#00ff00"}]);
    let shown = both(
        "text-hard",
        &line("Shade", json!({"fill":"#ff0000","textShadow":hard})),
        SIZE,
        PARITY,
    );
    let plain = cpu(&line("Shade", json!({"fill":"#ff0000"})), SIZE);
    for ((x, y), p) in pixels(&plain) {
        if p == RED {
            assert_eq!(shown.at(x, y), RED, "over the shadow");
            if plain.at(x + 6, y + 5) == GROUND {
                assert_eq!(shown.at(x + 6, y + 5), GREEN, "{x}, {y}: moved by 6 and 5");
            }
        }
    }
    // The first is on top, and one is as strong where the outline and the glyph overlap.
    let two = json!([{"x":0,"y":30,"color":"#00ff0080"},{"x":0,"y":30,"color":"#0000ff"}]);
    let look = json!({"fill":"#ff0000","textShadow":two,"decoration":under(),
        "textStroke":ring(json!("#ff0000"), 3.0, "outside")});
    let shown = both("text-shadows", &line("ll", look), SIZE, PARITY);
    let [mixed, blue] = [
        count(&shown, [0, 128, 127, 255]),
        count(&shown, [0, 0, 255, 255]),
    ];
    let twice = count(&shown, [0, 191, 64, 255]);
    assert!(
        mixed > 300 && blue == 0 && twice == 0,
        "{mixed} {blue} {twice}"
    );
    // A fill that is not there still casts one, as in CSS.
    let look = json!({"fill":"transparent","textShadow":hard});
    let shown = cpu(&line("Shade", look), SIZE);
    assert_eq!(count(&shown, GREEN), count(&plain, RED));
}

#[test]
fn a_blurred_shadow_is_the_blur_of_the_glyphs() {
    let soft = json!([{"x":0,"y":0,"blur":8,"color":"#000000"}]);
    let look = json!({"fill":"transparent","textShadow":soft});
    let shown = both("text-soft", &line("Illium", look), SIZE, PARITY);
    let sharp = cpu(&line("Illium", json!({"fill":"#000000"})), SIZE);
    for at in [(30, 55), (45, 60), (70, 50), (90, 66), (120, 78), (12, 60)] {
        let (ink, expected) = (
            255.0 - f64::from(shown.at(at.0, at.1)[0]),
            blur(&sharp, 4.0, at),
        );
        assert!((ink - expected).abs() < 4.0, "{at:?}: {ink} for {expected}");
    }
}

/// The ink of a black and white picture at `at`, blurred by hand.
pub fn blur(sharp: &Pixels, sigma: f64, at: (u32, u32)) -> f64 {
    let of = |((x, y), p): ((u32, u32), [u8; 4])| {
        let (dx, dy) = (
            f64::from(x) - f64::from(at.0),
            f64::from(y) - f64::from(at.1),
        );
        f64::from(255 - p[0]) * (-(dx * dx + dy * dy) / (2.0 * sigma * sigma)).exp()
    };
    pixels(sharp).map(of).sum::<f64>() / (std::f64::consts::TAU * sigma * sigma)
}

/// Beyond the widest filter a shadow is computed, and looks like the one of the filter.
#[test]
fn a_shadow_too_wide_for_the_filter_looks_the_same() {
    let shadow = json!([{"x":4,"y":6,"blur":10,"color":"#13182acc"}]);
    let looks = [
        json!({"fill":"transparent","textShadow":shadow}),
        json!({"fill":"transparent","textShadow":shadow,"decoration":under(),
            "textStroke":ring(json!("#ffffff00"), 2.0, "outside")}),
    ];
    for (i, look) in looks.into_iter().enumerate() {
        for scale in [2.0, 7.3] {
            let words = vec![text("t", None, [14.0, 45.0], &["Åg W"], look.clone())];
            let size = ((110.0 * scale) as u16, (70.0 * scale) as u16);
            let mut wide = drawn(words, scale);
            let filtered = cpu(&wide, size);
            wide.options.widest_blur = 1.0;
            let computed = both(&format!("text-wide-{i}-{scale}"), &wide, size, PARITY);
            let apart = filtered.apart(&computed);
            // The filter itself is off by up to 4.
            assert!(apart.most <= 6, "{i} at {scale}: {apart:?}");
            let inked = computed.rgba.len() / 4 - count(&computed, GROUND);
            assert!(inked * 4 > computed.rgba.len() / 4, "{inked}");
            // A part of it is the same part.
            let view = Rect::new(40.0, 36.0, 41.0 + 20.0 * scale, 37.0 + 20.0 * scale);
            wide.options.viewport = Some(view);
            let part = cpu(&wide, size);
            for y in view.y0 as u32..view.y1 as u32 {
                for x in view.x0 as u32..view.x1 as u32 {
                    let (a, b) = (part.at(x, y), computed.at(x, y));
                    assert!(near(a, b, 2), "{scale} at {x}, {y}: {a:?} {b:?}");
                }
            }
        }
    }
}

/// Closer to a Gaussian than the filter is.
#[test]
fn a_computed_shadow_is_the_blur_of_the_glyphs() {
    let shadow = json!([{"x":0,"y":0,"blur":10,"color":"#000000"}]);
    let of = |look: Value| {
        let words = text("t", None, [14.0, 45.0], &["Åg W"], look);
        let mut drawn = drawn(vec![words], 7.3);
        drawn.options.widest_blur = 1.0;
        cpu(&drawn, (800, 510))
    };
    let shown = of(json!({"fill":"transparent","textShadow":shadow}));
    let sharp = of(json!({"fill":"#000000"}));
    for at in [
        (153, 90),
        (200, 200),
        (300, 260),
        (400, 200),
        (150, 300),
        (600, 250),
        (650, 100),
    ] {
        let (ink, expected) = (
            255.0 - f64::from(shown.at(at.0, at.1)[0]),
            blur(&sharp, 36.5, at),
        );
        assert!(
            (ink - expected).abs() <= 2.0,
            "{at:?}: {ink} for {expected}"
        );
    }
}

#[test]
fn opacity_takes_text_outline_and_shadow_as_one() {
    let look = |opacity: f64| {
        let shadow = json!([{"x":5,"y":4,"blur":0,"color":"#00ff00"}]);
        json!({"fill":"#ff0000","opacity":opacity,"textShadow":shadow,
            "textStroke":ring(json!("#0000ff"), 2.0, "outside")})
    };
    let whole = cpu(&line("Group", look(1.0)), SIZE);
    let half = both("text-half", &line("Group", look(0.5)), SIZE, PARITY);
    for ((x, y), p) in pixels(&whole) {
        let expected = p.map(|v| ((u16::from(v) + 255) / 2) as u8);
        assert!(
            near(half.at(x, y), expected, 2),
            "{x}, {y}: {:?} for {p:?}",
            half.at(x, y)
        );
    }
}

/// Every look, in a frame that clips it, under a translucent group.
fn board() -> Vec<Value> {
    let diamond = json!({"type":"diamond","stops":[[0,"#ffffff"],[0.6,"#7a2ad0"],[1,"#13182a80"]]});
    let soft =
        json!([{"x":0,"y":3,"blur":7,"color":"#13182acc"},{"x":2,"y":2,"color":"#ff2d5580"}]);
    let looks = [
        json!({"fill":sweep(["#7a2ad0","#ff7a18"]),"textShadow":soft}),
        json!({"fill":"#ffffff","textStroke":ring(json!("#1f2a44"), 3.0, "outside"),"textShadow":soft}),
        json!({"fill":diamond,"textStroke":ring(diamond.clone(), 2.0, "center"),"decoration":under()}),
        json!({"fill":"#1f2a4460","textStroke":ring(sweep(["#e11d48","#22c55e80"]), 3.0, "outside")}),
        json!({"fill":{"type":"image","assetId":"halves"},"opacity":0.6,"textShadow":soft,
            "textStroke":ring(json!("#13182a"), 1.0, "inside")}),
    ];
    let frame = json!({"fill":"#f3f4f6","clip":true,"radius":28});
    let mut nodes = vec![node("f", None, "frame", [5.0, 5.0, 290.0, 230.0], frame)];
    for (i, look) in looks.into_iter().enumerate() {
        let at = [-12.0 + 40.0 * i as f64, 30.0 + 47.0 * i as f64];
        nodes.push(text(
            &i.to_string(),
            Some("f"),
            at,
            &["Åbc WMg over", "gy"],
            look,
        ));
    }
    let stroke = |paint: Value, more: Value| {
        let mut stroke = json!({"color":["#888","#888","#888","#888"],"paint":paint,
            "width":[5,5,5,5],"align":"center"});
        stroke
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        json!({"stroke":stroke,"radius":14})
    };
    for (i, look) in [
        stroke(
            sweep(["#7a2ad0", "#ff7a18"]),
            json!({"width":[9,2,4,6],"align":"outside"}),
        ),
        stroke(diamond, json!({"dash":[9,5]})),
        stroke(
            json!({"type":"image","assetId":"halves"}),
            json!({"align":"inside"}),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let at = [230.0 - 60.0 * i as f64, 150.0 + 25.0 * i as f64, 90.0, 60.0];
        nodes.push(node(&format!("s{i}"), Some("f"), "rectangle", at, look));
    }
    nodes
}

fn part(of: &Pixels, view: Rect) -> Vec<[u8; 4]> {
    let rows = view.y0 as u32..view.y1 as u32;
    rows.flat_map(|y| (view.x0 as u32..view.x1 as u32).map(move |x| (x, y)))
        .map(|(x, y)| of.at(x, y))
        .collect()
}

#[test]
fn a_board_and_an_export_look_alike() {
    for scale in [1.0, 1.5] {
        let size = ((300.0 * scale) as u16, (240.0 * scale) as u16);
        let with = |direct: bool, viewport: Option<Rect>| {
            let mut drawn = drawn(board(), scale);
            drawn.options.direct = direct;
            drawn.options.viewport = viewport;
            drawn
        };
        let name = format!("text-board-{scale}");
        let layered = both(&name, &with(false, None), size, PARITY);
        let direct = both(&format!("{name}-direct"), &with(true, None), size, PARITY);
        let apart = layered.apart(&direct);
        assert!(apart.most <= 8, "{scale}: {apart:?}");

        // A part of it, culled, is the same part. The filter of vello_cpu sees no more than what is
        // in view and what its blur reaches, so shadows are off by a step or two.
        let view = Rect::new(60.0, 40.0, 180.0, 150.0);
        let culled = cpu(&with(false, Some(view)), size);
        let parts = [&layered, &culled].map(|shown| part(shown, view));
        assert_eq!(parts[0], parts[1], "{scale}");
    }
}

/// What a text paints outside of its box is not culled with it, and is when it is out of view too.
#[test]
fn culling_counts_shadows_and_outlines() {
    let shadow = json!([{"x":0,"y":60,"blur":4,"color":"#000000"}]);
    let far = json!({"fill":"#ff0000","textShadow":shadow});
    let wide = json!({"fill":"#ff0000","textStroke":ring(json!("#0000ff"), 20.0, "outside")});
    let widest = json!({"fill":"#ff0000","textStroke":ring(json!("#0000ff"), 90.0, "outside")});
    for (look, [x, y], shows) in [
        (&far, [20.0, -10.0], true),
        (&wide, [20.0, -9.0], true),
        // Further away than a letter may be from its line.
        (&widest, [380.0, 70.0], true),
        (&far, [20.0, -90.0], false),
        (&wide, [20.0, -80.0], false),
    ] {
        let nodes = vec![text("t", None, [x, y], &["Hidden"], look.clone())];
        let mut all = drawn(nodes, 1.0);
        let shown = cpu(&all, SIZE);
        assert_eq!(count(&shown, GROUND) < 36_000, shows, "{look} at {y}");
        all.options.viewport = Some(Rect::new(0.0, 0.0, 300.0, 120.0));
        assert_eq!(cpu(&all, SIZE).rgba, shown.rgba, "{look} at {y}");
    }
}

/// Bars in the mean color of the fill and the outline, as much of each as they cover, without a shadow.
#[test]
fn text_too_small_to_read_is_bars() {
    let shadow = json!([{"x":0,"y":30,"color":"#000000"}]);
    let greek = |look: Value| {
        let mut drawn = line("Greek", look);
        drawn.options.greek_below_px = 50.0;
        both("text-greek", &drawn, SIZE, PARITY)
    };
    let bar = |parts: &[([u8; 3], f64)]| {
        let covered: f64 = parts.iter().map(|(_, share)| share).sum();
        let of = |k: usize| {
            let own = parts
                .iter()
                .map(|(color, share)| f64::from(color[k]) * share);
            (own.sum::<f64>() + 255.0 * (1.0 - covered)).round() as u8
        };
        [of(0), of(1), of(2), 255]
    };
    let paint = sweep(["#ff0000", "#0000ff"]);
    let line = |width: f64, align: &str| ring(json!("#00ff00"), width, align);
    let (red, green) = ([255, 0, 0], [0, 255, 0]);
    for (look, color) in [
        (
            json!({"fill":"#ff0000","textShadow":shadow}),
            bar(&[(red, 0.4)]),
        ),
        (
            json!({"fill":paint,"textStroke":line(1.0, "outside")}),
            bar(&[([128, 0, 128], 0.4), (green, 0.25)]),
        ),
        (
            json!({"fill":"#ff0000","textStroke":line(1.0, "center")}),
            bar(&[(red, 0.275), (green, 0.25)]),
        ),
        (
            json!({"fill":"#ff0000","textStroke":line(1.0, "inside")}),
            bar(&[(red, 0.15), (green, 0.25)]),
        ),
        // More than there is room for in a bar.
        (
            json!({"fill":"#ff0000","textStroke":line(6.4, "outside")}),
            bar(&[(red, 0.2), (green, 0.8)]),
        ),
        // Hollow: only its outline can be seen.
        (
            json!({"fill":"transparent","textStroke":line(2.0, "outside")}),
            bar(&[(green, 0.5)]),
        ),
    ] {
        let shown = greek(look.clone());
        assert_eq!(count(&shown, color), 110 * 22, "{look}");
        assert_eq!(count(&shown, GROUND), 300 * 120 - 110 * 22, "{look}");
    }
}

/// A bar is as dark as the line it stands for is up close, whatever it is that is dark in that.
#[test]
fn bars_are_about_as_dark_as_the_glyphs_they_stand_for() {
    let looks = [
        json!({"fill":"#000000"}),
        json!({"fill":"#ffffff","textStroke":ring(json!("#000000"), 3.0, "outside")}),
        json!({"fill":"#ffffff","textStroke":ring(json!("#000000"), 1.0, "outside")}),
        json!({"fill":"#ffffff","textStroke":ring(json!("#000000"), 2.0, "center")}),
        json!({"fill":"#ffffff","textStroke":ring(json!("#000000"), 1.0, "inside")}),
        json!({"fill":"#000000","textStroke":ring(json!("#ffffff"), 2.0, "center")}),
        json!({"fill":"transparent","textStroke":ring(json!("#000000"), 2.0, "outside")}),
    ];
    for look in looks {
        let dark = |greek: f64, scale: f64| {
            // As wide as its letters are, in the regular weight.
            let mut own = text("t", None, [20.0, 70.0], &["Hamburgefonstiv"], look.clone());
            own["fontId"] = json!("regular");
            own["lines"][0]["width"] = json!(322);
            let mut drawn = drawn(vec![own], scale);
            drawn.options.greek_below_px = greek;
            let shown = cpu(&drawn, (360, 120));
            let dark = pixels(&shown).map(|(_, pixel)| f64::from(255 - pixel[0]));
            dark.sum::<f64>() / scale / scale
        };
        let (glyphs, bars) = (dark(0.0, 1.0), dark(4.0, 0.09));
        assert!(
            (0.75..1.25).contains(&(bars / glyphs)),
            "{look}: {bars}, not {glyphs}"
        );
    }
}

/// A ring takes the paint of a box that its node fills.
#[test]
fn a_painted_stroke_runs_over_the_box_of_its_node() {
    const BOX: [f64; 4] = [40.0, 30.0, 200.0, 60.0];
    let stroke = |paint: &Value, more: Value| {
        let mut stroke = json!({"color":["#888","#888","#888","#888"],"paint":paint,
            "width":[8,8,8,8],"align":"center"});
        stroke
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        drawn(
            vec![node(
                "b",
                None,
                "rectangle",
                BOX,
                json!({"stroke":stroke,"radius":16}),
            )],
            1.0,
        )
    };
    for paint in [
        sweep(["#ff0000", "#0000ff"]),
        json!({"type":"radial","radius":[120,40],"stops":[[0,"#fc0"],[1,"#07f"]]}),
        json!({"type":"conic","stops":[[0,"#fc0"],[0.5,"#07f"],[1,"#fc0"]]}),
        json!({"type":"diamond","stops":[[0,"#fc0"],[1,"#07f"]]}),
        json!({"type":"image","assetId":"halves","fit":"fit"}),
    ] {
        let shown = both("stroke-paint", &stroke(&paint, json!({})), SIZE, PARITY);
        let boxed = cpu(
            &drawn(
                vec![node("b", None, "rectangle", BOX, json!({"fill":paint}))],
                1.0,
            ),
            SIZE,
        );
        for (x, y) in [(41, 60), (43, 50), (130, 32), (200, 87), (237, 60)] {
            assert!(
                near(shown.at(x, y), boxed.at(x, y), 2),
                "{paint} at {x}, {y}: {:?}",
                shown.at(x, y)
            );
        }
        assert_eq!(shown.at(140, 60), GROUND, "nothing inside");
        // On the outer half it goes on as at the edge of the box.
        assert_ne!(shown.at(38, 60), GROUND, "{paint}");
    }
    let paint = sweep(["#ff0000", "#0000ff"]);
    let sides = both(
        "stroke-sides",
        &stroke(&paint, json!({"width":[8,0,2,20],"align":"inside"})),
        SIZE,
        PARITY,
    );
    assert_ne!(sides.at(58, 60), GROUND, "20 px at the left");
    assert_eq!(sides.at(238, 60), GROUND, "none at the right");
    let dashed = both(
        "stroke-dash",
        &stroke(&paint, json!({"dash":[10,10]})),
        SIZE,
        PARITY,
    );
    let row: Vec<bool> = (60..220).map(|x| dashed.at(x, 30) == GROUND).collect();
    assert!(row.iter().filter(|gap| **gap).count() > 60 && row.contains(&false));
}

/// In one color it is the ring that a color gives, also around smoothed corners.
#[test]
fn a_painted_stroke_has_the_shape_of_any_other() {
    let ring = |align: &str, width: Value, smoothing: f64, paint: Option<Value>| {
        let mut stroke =
            json!({"color":["#b02040","#b02040","#b02040","#b02040"],"width":width,"align":align});
        if let Some(paint) = paint {
            stroke["paint"] = paint;
        }
        let look = json!({"stroke":stroke,"radius":[30, 8, 30, 0],"cornerSmoothing":smoothing});
        let bounds = [40.0, 25.0, 200.0, 70.0];
        drawn(vec![node("b", None, "rectangle", bounds, look)], 1.5)
    };
    let size = (450, 180);
    for align in ["inside", "center", "outside"] {
        for width in [json!([8, 8, 8, 8]), json!([2, 9, 0, 5])] {
            for smoothing in [0.0, 0.6, 1.0] {
                let paint = sweep(["#b02040", "#b02040"]);
                let name = format!("stroke-{align}-{smoothing}");
                let painted = ring(align, width.clone(), smoothing, Some(paint));
                let painted = both(&name, &painted, size, PARITY);
                let plain = cpu(&ring(align, width.clone(), smoothing, None), size);
                let apart = painted.apart(&plain);
                assert!(apart.most <= 1, "{name}, {width}: {apart:?}");
            }
        }
    }
}

/// Everything there is, to look at (`FAGENT_PICTURES`).
#[test]
fn sheet() {
    let dusk = sweep(["#7a2ad0", "#ff7a18"]);
    let faint = sweep(["#7a2ad0cc", "#ff7a1822"]);
    let palette = json!([
        [0, "#ff2d55"],
        [0.33, "#ffcc00"],
        [0.66, "#34c759"],
        [1, "#ff2d55"]
    ]);
    let soft = json!([{"x":0,"y":6,"blur":10,"color":"#13182a99"}]);
    let hard = json!([{"x":3,"y":3,"color":"#f00"},{"x":6,"y":6,"color":"#0000ff80"}]);
    let ink = || json!("#1f2a44");
    let looks = [
        ("Gradient", json!({"fill":dusk,"decoration":under()})),
        (
            "Outside",
            json!({"fill":"#fff","textStroke":ring(ink(), 3.0, "outside")}),
        ),
        (
            "Çentęr Å",
            json!({"fill":"#ffd34d","textStroke":ring(ink(), 3.0, "center")}),
        ),
        (
            "Inçidę Å",
            json!({"fill":"#ffd34d","textStroke":ring(ink(), 2.0, "inside")}),
        ),
        (
            "Glaçs fÅ",
            json!({"fill":"#1f2a4440","textStroke":ring(json!("#e11d48"), 3.0, "outside")}),
        ),
        (
            "Hollow",
            json!({"fill":"transparent","textStroke":ring(dusk.clone(), 2.0, "outside")}),
        ),
        (
            "Conic wheel",
            json!({"fill":{"type":"conic","stops":palette}}),
        ),
        ("Shadow", json!({"textShadow":soft})),
        (
            "Two gy",
            json!({"fill":"#fff","textShadow":hard,"decoration":under(),
            "textStroke":ring(ink(), 2.0, "outside")}),
        ),
        (
            "Half gy",
            json!({"fill":dusk,"textShadow":soft,"decoration":under(),"opacity":0.5,
            "textStroke":ring(json!("#fff"), 3.0, "outside")}),
        ),
        (
            "MWAVk4",
            json!({"fill":"#fff","textStroke":ring(ink(), 5.0, "outside")}),
        ),
        (
            "aeogB8",
            json!({"fill":"#fff8","textStroke":ring(json!("#1f2a4480"), 9.0, "outside")}),
        ),
        (
            "Pictures",
            json!({"fill":{"type":"image","assetId":"halves","fit":"tile","scale":0.6}}),
        ),
        (
            "Diamond",
            json!({"fill":{"type":"diamond","stops":[[0,"#ff2d55"],[1,"#13182a"]]},
            "textStroke":ring(json!("#ffcc00"), 2.0, "outside")}),
        ),
        (
            "Fade",
            json!({"fill":faint,"textStroke":ring(ink(), 1.0, "outside")}),
        ),
    ];
    let mut nodes = vec![node(
        "back",
        None,
        "rectangle",
        [0.0, 0.0, 900.0, 620.0],
        json!({"fill":"#e8edf5"}),
    )];
    for (i, (line, look)) in looks.into_iter().enumerate() {
        let at = [30.0 + 300.0 * (i % 3) as f64, 70.0 + 90.0 * (i / 3) as f64];
        let mut n = text(&i.to_string(), None, at, &[line], look);
        n["bounds"]["width"] = json!(200);
        n["lines"][0]["width"] = json!(180);
        nodes.push(n);
    }
    let boxes = [
        json!({"paint":dusk,"width":[4,4,4,4],"align":"inside"}),
        json!({"paint":dusk,"width":[10,4,2,4],"align":"outside"}),
        json!({"paint":dusk,"width":[4,4,4,4],"align":"center","dash":[14,8]}),
        json!({"paint":{"type":"conic","stops":palette},"width":[6,6,6,6],"align":"center"}),
        json!({"paint":dusk,"width":[8,8,8,8],"align":"inside"}),
    ];
    for (i, mut stroke) in boxes.into_iter().enumerate() {
        stroke["color"] = json!(["#000", "#000", "#000", "#000"]);
        let bounds = [30.0 + 174.0 * i as f64, 510.0, 140.0, 70.0];
        let mut look = json!({"stroke":stroke,"radius":18,"fill":"#ffffff80"});
        if i == 4 {
            look["cornerSmoothing"] = json!(1);
        }
        nodes.push(node(&format!("box{i}"), None, "rectangle", bounds, look));
    }
    both("text-sheet", &drawn(nodes, 2.0), (1800, 1240), PARITY);
}
