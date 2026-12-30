//! Vectors on `vello_cpu`: the pictures of real icons, how their paint blends, and that nothing of
//! it leaks into what is drawn next.
use crate::lod_tests::lod;
use crate::nesting_tests::Nesting;
use crate::tests::{node, px, render, scene};
use crate::{encode_prepared, EncodeOptions, PaintScene, Prepared, Resources};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use vello_common::kurbo::{Affine, Rect};
use vello_common::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext};

const INK: &str = "#17324d";
const SQUARE: &str = "M0 0h24v24H0z";
const RING: &str = "M0 0h24v24H0zM6 6h12v12H6z";
const RED: [u8; 4] = [255, 0, 0, 255];

pub(crate) fn vector(id: &str, bounds: [f32; 4], vector: Value) -> Value {
    let mut all = json!({"viewBox": [0, 0, 24, 24]});
    let fields = all.as_object_mut().unwrap();
    fields.extend(vector.as_object().unwrap().clone());
    node(id, None, "vector", bounds, json!({"vector": all}))
}

/// The scene field of every icon in the fixture.
pub(crate) fn icons() -> Vec<Value> {
    let icons = include_str!("../../vector/fixtures/icons.json");
    let icons: Vec<Value> = serde_json::from_str(icons).unwrap();
    let icons = icons.iter().map(|icon| {
        let mut own = json!({"viewBox": icon["viewBox"], "parts": icon["parts"]});
        if own["parts"].is_null() {
            own["parts"] = json!([{"d": icon["d"]}]);
        }
        if let Some(rule) = icon.get("fillRule") {
            own["parts"][0]["fillRule"] = rule.clone();
        }
        match icon.get("strokeWidth") {
            None => own["fill"] = json!(INK),
            Some(width) => {
                own["stroke"] =
                    json!({"color": INK, "width": width, "cap": "round", "join": "round"});
            }
        }
        own
    });
    icons.collect()
}

fn one(vector: Value) -> PaintScene {
    scene(
        vec![self::vector("v", [0.0, 0.0, 24.0, 24.0], vector)],
        24.0,
        24.0,
    )
}

fn draw(scene: &PaintScene) -> (Vec<u8>, u16) {
    let (data, width, _) = render(scene, EncodeOptions::default());
    (data, width)
}

/// Premultiplied pixels of a `size` view.
fn look(scene: &PaintScene, camera: Affine, (w, h): (u16, u16), options: EncodeOptions) -> Vec<u8> {
    let options = EncodeOptions {
        viewport: Some(Rect::new(0.0, 0.0, w.into(), h.into())),
        ..options
    };
    let mut context = RenderContext::new(w, h);
    let prepared = Prepared::new(scene);
    let mut resources = Resources::new();
    encode_prepared(
        &mut context,
        scene,
        &prepared,
        &mut resources,
        camera,
        options,
    );
    context.flush();
    let mut pixmap = Pixmap::new(w, h);
    context.render(&mut pixmap, &mut vello_cpu::Resources::new());
    pixmap.take_rgba8(ImageAlphaType::AlphaPremultiplied)
}

/// `spikes/vector-parity` compares these pictures with Chromium's. When a change of the renderer
/// moves them, run it again before pinning new ones.
#[test]
fn icons_look_as_they_did_when_they_were_compared() {
    let icons = icons();
    assert_eq!(icons.len(), 14);
    let at = |i: usize| [4.0 + 32.0 * i as f32, 4.0, 24.0, 24.0];
    let nodes = icons.into_iter().enumerate();
    let nodes = nodes.map(|(i, icon)| vector(&format!("v{i}"), at(i), icon));
    let sheet = scene(nodes.collect(), 448.0, 32.0);
    let hash = |scale: u16| {
        let size = (448 * scale, 32 * scale);
        let camera = Affine::scale(scale.into());
        let picture = look(&sheet, camera, size, EncodeOptions::default());
        format!("{:x}", Sha256::digest(picture))
    };
    let hashes = [hash(1), hash(2)];
    // Others may round a pixel differently.
    if cfg!(target_arch = "aarch64") {
        assert_eq!(
            hashes,
            [
                "5937cfc13a9bf641e831b798563646e998030c105ebfecf0015e38edc59af189",
                "fdb69af97c9a6022d91e4f036f8f586df8331b296692930d27275ecac3f308e2",
            ]
        );
    }
}

#[test]
fn a_fill_and_its_stroke_blend_as_one_picture() {
    // The stroke covers the outer 6 px of the square, half of it over the fill.
    let both = json!({"fill": "#ff0000", "parts": [{"d": "M4 4h16v16H4z"}],
        "stroke": {"color": "#0000ff", "width": 6}});
    let mut half = one(both.clone());
    half.nodes[0].opacity = 0.5;
    let (data, w, stats) = render(&half, EncodeOptions::default());
    assert_eq!(stats.opacity_layers, 1);
    assert_eq!(px(&data, w, 12, 12), [255, 0, 0, 128]);
    assert_eq!(
        px(&data, w, 5, 12),
        [0, 0, 255, 128],
        "no red under the blue"
    );
    // One piece needs no layer, and none is a piece that nobody would see.
    for alone in [
        json!({"fill": "#ff0000", "parts": [{"d": SQUARE}]}),
        json!({"fill": "#ff0000", "parts": [{"d": SQUARE}, {"d": SQUARE, "fill": "none"},
            {"d": SQUARE, "opacity": 0}, {"d": "M0 0h9"}]}),
    ] {
        let mut alone = one(alone);
        alone.nodes[0].opacity = 0.5;
        let (data, w, stats) = render(&alone, EncodeOptions::default());
        assert_eq!(stats.opacity_layers, 0);
        assert_eq!(px(&data, w, 12, 12), [255, 0, 0, 128]);
    }
    // The opacity of an entry is no group: its paints blend one by one.
    let mut entry = both;
    entry["parts"][0]["opacity"] = json!(0.5);
    let (data, w) = draw(&one(entry));
    let [r, _, b, a] = px(&data, w, 5, 12);
    assert!(r > 60 && b > 100 && a > 180, "{r} {b} {a}");
}

/// What comes after a vector is drawn with the fill rule, transform and paint it had before.
#[test]
fn nothing_of_a_vector_leaks_into_the_next_node() {
    let gradient =
        json!({"type": "linear", "angle": 90, "stops": [[0, "#ff0000"], [1, "#0000ff"]]});
    let parts = json!([{"d": RING, "fillRule": "evenodd"}]);
    for fill in [json!("#ff0000"), gradient] {
        let odd = vector(
            "odd",
            [0.0, 0.0, 48.0, 48.0],
            json!({"fill": fill, "parts": parts}),
        );
        let same = vector(
            "same",
            [48.0, 0.0, 48.0, 48.0],
            json!({"fill": "#ff0000", "parts": [{"d": RING}]}),
        );
        let boxed = node(
            "box",
            None,
            "rectangle",
            [96.0, 0.0, 48.0, 48.0],
            json!({"fill": "#ff0000", "stroke": {"color": ["#00ff00", "#00ff00", "#00ff00", "#00ff00"],
                "width": [4, 4, 4, 4], "align": "inside"}}),
        );
        let (data, w) = draw(&scene(vec![odd, same, boxed], 144.0, 48.0));
        assert_eq!(px(&data, w, 24, 24)[3], 0, "the hole");
        assert_ne!(px(&data, w, 6, 24)[3], 0);
        assert_eq!(px(&data, w, 72, 24), RED, "both run the same way");
        assert_eq!(px(&data, w, 120, 24), RED);
        assert_eq!(px(&data, w, 97, 24), [0, 255, 0, 255]);
        assert_eq!(px(&data, w, 143, 47), [0, 255, 0, 255]);
    }
}

#[test]
fn a_gradient_spans_the_box_of_the_node() {
    let gradient =
        json!({"type": "linear", "angle": 90, "stops": [[0, "#000000"], [1, "#ffffff"]]});
    // In 96×48 the view box is 48 px wide, from 24 to 72: a quarter to three quarters of the way.
    let wide = |view_box: Value, d: &str, fill: &Value| {
        let v = json!({"viewBox": view_box, "fill": fill, "parts": [{"d": d}]});
        draw(&scene(
            vec![vector("v", [0.0, 0.0, 96.0, 48.0], v)],
            96.0,
            48.0,
        ))
    };
    for (view_box, d) in [
        (json!([0, 0, 24, 24]), SQUARE),
        (json!([0, -960, 960, 960]), "M0-960h960V0H0z"),
    ] {
        let (data, w) = wide(view_box, d, &gradient);
        assert_eq!(px(&data, w, 20, 24)[3], 0, "outside of the view box");
        for x in [25, 48, 70] {
            let expected = 255.0 * (x as f64 + 0.5) / 96.0;
            let grey = f64::from(px(&data, w, x, 24)[0]);
            assert!((grey - expected).abs() < 3.0, "{x}: {grey} {expected}");
        }
    }
    let radial = json!({"type": "radial", "center": [0.5, 0.5], "radius": 24,
        "stops": [[0, "#ffffff"], [1, "#000000"]]});
    let (data, w) = wide(json!([0, 0, 24, 24]), SQUARE, &radial);
    let grey = |x: usize| px(&data, w, x, 24)[0];
    assert!(grey(48) > 245 && grey(26) < 30 && (118..138).contains(&grey(60)));
}

#[test]
fn a_view_box_is_centered_and_what_leaves_it_is_painted() {
    // 30×30 for a view box of 120×24: 6 px high, from 12 to 18.
    let v =
        json!({"viewBox": [0, 0, 120, 24], "fill": "#ff0000", "parts": [{"d": "M0 0h120v24H0z"}]});
    let (data, w) = draw(&scene(
        vec![vector("v", [0.0, 0.0, 30.0, 30.0], v)],
        30.0,
        30.0,
    ));
    assert_eq!(px(&data, w, 15, 11)[3], 0);
    assert_eq!((px(&data, w, 1, 12), px(&data, w, 28, 17)), (RED, RED));
    assert_eq!(px(&data, w, 15, 18)[3], 0);
    // Only what is outside of the box is in view, so it must not be culled.
    let v = json!({"fill": "#ff0000", "parts": [{"d": "M-24 0h72v24h-72z"}]});
    let out = scene(vec![vector("v", [100.0, 0.0, 24.0, 24.0], v)], 200.0, 24.0);
    let camera = Affine::translate((-76.0, 0.0));
    let data = look(&out, camera, (24, 24), EncodeOptions::default());
    assert_eq!(px(&data, 24, 12, 12), RED);
}

#[test]
fn an_icon_too_small_to_have_a_shape_becomes_its_color() {
    let stand_in = |vector: Value| {
        let color = Prepared::new(&one(vector)).lod.color(0);
        color.to_rgba8().to_u8_array()
    };
    let color = |v: Value, expected: [u8; 4]| {
        let own = stand_in(v);
        let near = own.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 4);
        assert!(near, "{own:?} {expected:?}");
    };
    // Three quarters of the box, whichever way its shapes run.
    color(
        json!({"fill": "#ff0000", "parts": [{"d": RING, "fillRule": "evenodd"}]}),
        [255, 0, 0, 191],
    );
    let apart = "M0 0h24v9H0zM0 15v9h24v-9z";
    color(
        json!({"fill": "#ff0000", "parts": [{"d": apart}]}),
        [255, 0, 0, 191],
    );
    // The upper part hides the lower one, and what is out of the box counts as well.
    let two =
        json!([{"d": SQUARE, "fill": "#ff0000"}, {"d": "M-24 0h72v24h-72z", "fill": "#0000ff"}]);
    color(json!({"parts": two}), [0, 0, 255, 255]);
    let line =
        json!({"stroke": {"color": INK, "width": 4, "cap": "butt"}, "parts": [{"d": "M0 12h24"}]});
    color(line, [23, 50, 77, 43]);
    // The thinnest icon covers 48 of 576 px².
    for icon in icons() {
        assert!(stand_in(icon.clone())[3] > 18, "{icon}");
    }
    // The encoder draws it.
    let icon = one(json!({"fill": "#ff0000", "parts": [{"d": SQUARE}]}));
    let data = look(&icon, Affine::scale(0.25), (8, 8), lod(41.0, 0.25));
    assert_eq!(px(&data, 8, 2, 2), RED);
}

/// Drawn for `0 -960 960 960`, in the default view box: 480×540 px above a node of 24×24.
#[test]
fn a_path_far_larger_than_its_box_stays_until_it_is_small_itself() {
    let home = "M240-200h120v-240h240v240h120v-360L480-740 240-560v360Z";
    let home = json!({"fill": "#000000", "parts": [{"d": home}]});
    let page = scene(
        vec![vector("v", [0.0, 800.0, 24.0, 24.0], home)],
        800.0,
        900.0,
    );
    let ink = |scale: f64, options: EncodeOptions| {
        let data = look(&page, Affine::scale(scale), (320, 320), options);
        data.chunks(4).map(|p| f64::from(p[3]) / 255.0).sum::<f64>()
    };
    let exact = |scale: f64| ink(scale, EncodeOptions::default());
    // At 35 % it is 189 px high, and the box of the node 8.
    assert!(exact(0.35) > 19_000.0);
    assert_eq!(ink(0.35, lod(41.0, 0.35)), exact(0.35));
    // At 4 % it is 22 px high, and its stand-in covers as much as it does.
    let (small, stand_in) = (exact(0.04), ink(0.04, lod(41.0, 0.04)));
    assert!((stand_in / small - 1.0).abs() < 0.1, "{stand_in} {small}");
}

/// Whatever paints them and whatever they cast. What a stroke says of miters or dashes it does not
/// have makes no other outline.
#[test]
fn two_hundred_equal_icons_have_one_outline_and_its_lines_once() {
    let paint = json!({"type":"linear","stops":[[0,"#7a2ad0"],[1,"#ff7a18"]]});
    let strokes = [
        json!({"color":INK,"width":2}),
        json!({"color":paint,"width":2,"miterLimit":9}),
        json!({"color":"#ff0000","width":2,"dashOffset":3}),
    ];
    let icon = |i: usize| {
        let stroke = &strokes[i % 3];
        let shadow = json!([{"y":2,"blur":4 * (i % 2),"color":"#000000"}]);
        let v = json!({"stroke":stroke,"shadow":shadow,"parts":[{"d":"M20 6 9 17l-5-5"}]});
        vector(
            &format!("v{i}"),
            [(i % 20 * 30) as f32, (i / 20 * 30) as f32, 24.0, 24.0],
            v,
        )
    };
    let sheet = scene((0..200).map(icon).collect(), 600.0, 300.0);
    let prepared = Prepared::new(&sheet);
    let piece = |i: usize| prepared.vectors.get(i).unwrap().pieces[0].drawn();
    assert!((1..200).all(|i| Arc::ptr_eq(piece(0), piece(i))));
    let bytes = prepared.vectors.heap_bytes();
    let mut context = RenderContext::new(600, 300);
    let resources = &mut Resources::new();
    let options = EncodeOptions::default();
    encode_prepared(
        &mut context,
        &sheet,
        &prepared,
        resources,
        Affine::IDENTITY,
        options,
    );
    let lines = size_of_val(piece(0).lines(1.0).path().elements());
    let grown = prepared.vectors.heap_bytes() - bytes;
    assert!(grown < 2 * lines + 500, "{grown} for {lines}");
    // Another pattern, or another start in it, is another outline.
    let dashed = |offset: f64, lengths: &[f64]| {
        let stroke = json!({"color":INK,"width":2,"dash":lengths,"dashOffset":offset});
        json!({"stroke":stroke,"parts":[{"d":"M20 6 9 17l-5-5"}]})
    };
    let all = [
        dashed(0.0, &[2.0, 1.0]),
        dashed(1.0, &[2.0, 1.0]),
        dashed(0.0, &[2.0, 1.0, 1.0, 1.0]),
    ];
    let nodes = all
        .into_iter()
        .chain([dashed(0.0, &[2.0, 1.0])])
        .enumerate();
    let nodes = nodes.map(|(i, v)| vector(&i.to_string(), [0.0, 0.0, 24.0, 24.0], v));
    let prepared = Prepared::new(&scene(nodes.collect(), 24.0, 24.0));
    let piece = |i: usize| prepared.vectors.get(i).unwrap().pieces[0].drawn();
    assert!(Arc::ptr_eq(piece(0), piece(3)));
    assert!(!Arc::ptr_eq(piece(0), piece(1)) && !Arc::ptr_eq(piece(0), piece(2)));
}

/// The two parts of a diamond are layers, which may not be in the path of a clip.
#[test]
fn a_stroke_that_needs_layers_is_cut_by_one_at_an_edge() {
    let paint = json!({"type":"diamond","stops":[[0,"#ff0000"],[1,"#0000ff"]]});
    let icon = json!({"stroke":{"color":paint,"width":6},"parts":[{"d":"M0 12h24"}]});
    let mut icon = vector("v", [30.0, 10.0, 24.0, 24.0], icon);
    icon["parentId"] = json!("f");
    let frame = json!({"fill":"#ffffff","clip":true});
    let frame = node("f", None, "frame", [0.0, 0.0, 40.0, 40.0], frame);
    let sheet = scene(vec![frame, icon], 60.0, 40.0);
    let options = EncodeOptions {
        direct: true,
        ..EncodeOptions::default()
    };
    let mut nesting = Nesting::default();
    let (prepared, resources) = (Prepared::new(&sheet), &mut Resources::new());
    encode_prepared(
        &mut nesting,
        &sheet,
        &prepared,
        resources,
        Affine::IDENTITY,
        options,
    );
    nesting.finish();
    let direct = look(&sheet, Affine::IDENTITY, (60, 40), options);
    let layered = look(&sheet, Affine::IDENTITY, (60, 40), EncodeOptions::default());
    assert_eq!(direct, layered);
    assert_eq!(px(&direct, 60, 45, 22)[3], 0, "beyond the frame");
}

/// Its shadow is left out, and its stroke counts in the mean of its paint.
#[test]
fn the_stand_in_of_an_icon_has_the_mean_of_its_stroke() {
    let paint = json!({"type":"linear","angle":90,"stops":[[0,"#ff0000"],[1,"#0000ff"]]});
    let shadow = json!([{"y":2,"blur":4,"color":"#00ff00"}]);
    let v = json!({"stroke":{"color":paint,"width":12,"cap":"butt"},"shadow":shadow,
        "parts":[{"d":"M0 12h24"}]});
    let prepared = Prepared::new(&one(v));
    let [r, g, b, a] = prepared.lod.premul(0).map(|v| (v * 255.0).round() as u8);
    assert_eq!((r, g, b, a), (64, 0, 64, 128));
    let reach = prepared.extents[0];
    assert!(reach.y1 >= 18.0 + 2.0 + 6.0 && reach.y1 < 32.0, "{reach:?}");
}

#[test]
fn equal_paths_with_equal_strokes_share_an_outline() {
    let thin = json!({"color": INK, "width": 2});
    let icon = |stroke: &Value, x: f32, size: f32| {
        let v = json!({"stroke": stroke, "parts": [{"d": "M20 6 9 17l-5-5"}]});
        vector(&format!("v{x}"), [x, 0.0, size, size], v)
    };
    let mut other = thin.clone();
    other["color"] = json!("#ff0000");
    let nodes = vec![
        icon(&thin, 0.0, 24.0),
        icon(&other, 24.0, 16.0),
        icon(&json!({"color": INK, "width": 1.5}), 48.0, 24.0),
        node("box", None, "rectangle", [0.0, 0.0, 9.0, 9.0], json!({})),
    ];
    let prepared = Prepared::new(&scene(nodes, 100.0, 24.0));
    let outline = |i: usize| prepared.vectors.get(i).unwrap().pieces[0].drawn();
    assert!(
        Arc::ptr_eq(outline(0), outline(1)),
        "color and size are apart"
    );
    assert!(!Arc::ptr_eq(outline(0), outline(2)));
    assert!(prepared.vectors.get(3).is_none());
    let plain = scene(
        vec![node("box", None, "frame", [0.0; 4], json!({}))],
        9.0,
        9.0,
    );
    assert_eq!(Prepared::new(&plain).vectors.heap_bytes(), 0);
    assert!(prepared.vectors.heap_bytes() > 0);
}

/// Each size is at a step of its own, so all of them are drawn from what is kept.
#[test]
fn an_icon_in_several_sizes_keeps_its_lines_between_pictures() {
    let sizes = [16.0, 20.0, 24.0, 32.0, 48.0];
    let icon = |(i, size): (usize, f32)| {
        let ring =
            json!({"fill": INK, "parts": [{"d": "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20"}]});
        vector(&format!("v{i}"), [50.0 * i as f32, 0.0, size, size], ring)
    };
    let nodes = sizes.into_iter().enumerate().map(icon).collect();
    let prepared = Prepared::new(&scene(nodes, 250.0, 48.0));
    let picture = |zoom: f64| {
        let lines = |i: usize| {
            let vector = prepared.vectors.get(i).unwrap();
            let [scale, ..] = vector.at.as_coeffs();
            vector.pieces[0].drawn().lines(zoom * scale)
        };
        (0..sizes.len()).map(lines).collect::<Vec<_>>()
    };
    let same = |a: &[Arc<_>], b: &[Arc<_>]| a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b));
    let (board, cover) = (picture(2.0), picture(1.0));
    assert!(same(&board, &picture(2.0)) && same(&cover, &picture(1.0)));
}

/// The engine draws scenes that nothing validated: what cannot be drawn is left out.
#[test]
fn vectors_that_make_no_sense_draw_nothing() {
    let tiny = 1e-40_f32;
    for v in [
        json!({"viewBox": [0, 0, 0, 24], "parts": [{"d": SQUARE}]}),
        json!({"viewBox": [0, 0, -1, 24], "parts": [{"d": SQUARE}]}),
        // Scaled up until it would reach further than numbers do.
        json!({"viewBox": [0, 0, tiny, tiny], "parts": [{"d": SQUARE}]}),
        json!({"viewBox": [0, 0, 0.001, 0.001], "parts": [{"d": "M0 0L99999 0 0 99999"}]}),
        json!({"parts": [{"d": ""}]}),
        json!({"parts": [{"d": "M0 0L1e999 5"}]}),
        json!({"parts": [{"d": "junk"}]}),
        json!({"parts": []}),
        json!({"fill": "url(#a)", "parts": [{"d": SQUARE}]}),
        json!({"stroke": {"color": INK, "width": 0}, "parts": [{"d": SQUARE}]}),
    ] {
        let s = one(v.clone());
        for options in [EncodeOptions::default(), lod(41.0, 0.25)] {
            let data = look(&s, Affine::IDENTITY, (24, 24), options);
            assert!(data.iter().all(|v| *v == 0), "{v}");
        }
        assert_eq!(
            Prepared::new(&s).extents[0],
            Rect::new(0.0, 0.0, 24.0, 24.0)
        );
    }
    let empty = vector(
        "v",
        [0.0, 0.0, 24.0, 0.0],
        json!({"parts": [{"d": SQUARE}]}),
    );
    let (data, _) = draw(&scene(vec![empty], 24.0, 24.0));
    assert!(data.iter().all(|v| *v == 0));
}
