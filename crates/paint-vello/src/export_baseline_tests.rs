//! Task 65: above scale 1, texts of an export are on the device pixels where Chrome puts them on
//! such a screen. Up to scale 1, and in the viewers, they are where the scene has them.
use super::bands::Bands;
use super::{render, render_png_with};
use crate::tests::node;
use crate::{encode, EncodeOptions, Resources as Loaded};
use fagent_paint_core::{PaintScene, Raster, RenderOptions, ResourceBytes, Resources};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::ops::Range;
use vello_common::kurbo::Affine;
use vello_common::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext};

const FONT: &[u8] = include_bytes!("../../../renderer/fonts/NotoSans.ttf");
const WIDTH: usize = 100;
const HEIGHT: usize = 60;

fn hash() -> String {
    format!("{:x}", Sha256::digest(FONT))
}

fn scene(nodes: Vec<Value>) -> Value {
    json!({"schemaVersion":1,"coordinateSpace":"frame-local",
        "provenance":{"projectId":"p","revision":1,"frameId":"f",
            "viewport":{"width":WIDTH,"height":HEIGHT},
            "theme":"default","state":"default","sceneVersion":"scene-3","rendererVersion":"web-4",
            "sourceSceneKey":"key","fontManifestHash":"fonts","assetManifestHash":"assets"},
        "nodes":nodes,
        "fonts":[{"id":"noto","family":"Noto","weight":400,"style":"normal","hash":hash(),"url":"unused"}],
        "assets":[],"diagnostics":[]})
}

/// Two lines of 15/18 with their top at `top`. Layout has their baselines 15 and 33 px below it.
fn text(top: f32, extra: Value) -> Value {
    let mut look = json!({"fontId":"noto","fill":"#000000","fontSize":15,"lineHeight":18,
        "lines":[{"text":"H","x":0,"y":15,"width":60},{"text":"H","x":0,"y":33,"width":60}]});
    let extra = extra.as_object().unwrap().clone();
    look.as_object_mut().unwrap().extend(extra);
    node("text", None, "text", [10.0, top, 60.0, 36.0], look)
}

fn with_font<T>(f: impl FnOnce(&Resources<'_>) -> T) -> T {
    let hash = hash();
    let mut resources = Resources::default();
    let bytes = ResourceBytes {
        hash: &hash,
        bytes: FONT,
    };
    resources.fonts.insert("noto".into(), bytes);
    f(&resources)
}

fn scaled(scale: f64) -> RenderOptions<'static> {
    RenderOptions {
        scale,
        ..Default::default()
    }
}

fn export(nodes: Vec<Value>, scale: f64) -> Raster {
    let scene: PaintScene = serde_json::from_value(scene(nodes)).unwrap();
    with_font(|fonts| render(&scene, fonts, &scaled(scale)).unwrap())
}

/// The scene as a viewer without level of detail draws it: premultiplied RGBA8.
fn viewed(nodes: Vec<Value>, scale: f64) -> Raster {
    let scene: crate::PaintScene = serde_json::from_value(scene(nodes)).unwrap();
    let mut fonts = Loaded::new();
    fonts.add_font(&scene.fonts[0], FONT).unwrap();
    let (width, height) = scene.device_size(scale).unwrap();
    let mut context = RenderContext::new(width as u16, height as u16);
    let camera = Affine::scale(scale);
    let options = EncodeOptions::default();
    encode(&mut context, &scene, &mut fonts, camera, options);
    context.flush();
    let mut pixmap = Pixmap::new(width as u16, height as u16);
    context.render(&mut pixmap, &mut vello_cpu::Resources::new());
    Raster {
        width,
        height,
        rgba: pixmap.take_rgba8(ImageAlphaType::AlphaPremultiplied),
        draw: Default::default(),
        source_scene_key: String::new(),
        diagnostics: Vec::new(),
        readiness: Vec::new(),
    }
}

/// The rows with ink between CSS px `x` of a picture, one range for each part. The last row of a
/// part has to be as dark as the one above it: a baseline between two rows leaves a pale one.
fn rows(raster: &Raster, scale: f64, x: Range<f64>) -> Vec<Range<usize>> {
    let width = raster.width as usize;
    let columns = (x.start * scale) as usize..(x.end * scale) as usize;
    let alpha = |y: usize| {
        let row = columns
            .clone()
            .map(|x| raster.rgba[(y * width + x) * 4 + 3]);
        row.max().unwrap()
    };
    let mut parts: Vec<Range<usize>> = Vec::new();
    for y in 0..raster.height as usize {
        match parts.last_mut() {
            _ if alpha(y) == 0 => {}
            Some(part) if part.end == y => part.end = y + 1,
            _ => parts.push(y..y + 1),
        }
    }
    for part in &parts {
        let [above, last] = [part.end - 2, part.end - 1].map(alpha);
        assert_eq!(last, above, "{part:?} ends between rows");
    }
    parts
}

fn baselines(raster: &Raster, scale: f64) -> Vec<usize> {
    let letters = rows(raster, scale, 10.0..25.0);
    letters.iter().map(|rows| rows.end).collect()
}

/// Chrome 156 on macOS has the baseline of 15/18 at 22 device px below the top at 1.5x, 29 at 2x and
/// 44 at 3x. One between two rows goes to the nearer row, from the middle to the lower one.
#[test]
fn baselines_are_on_the_rows_where_chrome_has_them() {
    for (scale, top, expected) in [
        (2.0, 4.0, [37, 73]),
        (2.0, 4.125, [37, 73]),
        (2.0, 4.25, [38, 74]),
        (2.0, 4.5, [38, 74]),
        (3.0, 4.0, [56, 110]),
        (3.0, 4.125, [56, 110]),
        (3.0, 4.25, [57, 111]),
        (3.0, 4.5, [58, 112]),
        (1.5, 4.0, [28, 55]),
        (1.5, 4.25, [28, 55]),
        (1.5, 4.5, [29, 56]),
    ] {
        let raster = export(vec![text(top, json!({}))], scale);
        assert_eq!(baselines(&raster, scale), expected, "{scale}x at {top}");
        // Two parts of a group that share its opacity are drawn in a layer.
        let mut faded = text(top, json!({}));
        faded["parentId"] = json!("group");
        let group = node(
            "group",
            None,
            "frame",
            [0.0, 0.0, 100.0, 60.0],
            json!({"opacity":0.5}),
        );
        let beside = node(
            "beside",
            Some("group"),
            "rectangle",
            [80.0, 0.0, 10.0, 60.0],
            json!({"fill":"#ff0000"}),
        );
        let raster = export(vec![group, faded, beside], scale);
        assert_eq!(raster.draw.opacity_layers, 1);
        assert_eq!(baselines(&raster, scale), expected, "{scale}x in a group");
    }
}

/// 100 px exported as 220 are drawn a little under 2.2x, so that there is no column 221. Its texts
/// are on the rows of 2.2x, also one whose baseline is in the middle between two rows.
#[test]
fn an_export_by_width_has_the_baselines_of_its_scale() {
    let look = json!({"fontSize":14,"lineHeight":20,
        "lines":[{"text":"H","x":0,"y":15,"width":60},{"text":"H","x":0,"y":35,"width":60}]});
    for (top, expected) in [(4.0, [43, 87]), (2.5, [40, 84])] {
        for scale in [2.2, (220.0 - 1e-6) / 100.0] {
            let raster = export(vec![text(top, look.clone())], scale);
            assert_eq!(baselines(&raster, scale), expected, "{scale}x at {top}");
        }
    }
}

/// The second baseline is at row 114.5, which comes out a little under it.
#[test]
fn a_baseline_in_the_middle_goes_to_the_lower_row_at_odd_scales_too() {
    let raster = export(vec![text(17.0, json!({}))], 2.3);
    assert_eq!(baselines(&raster, 2.3), [73, 115]);
}

/// The lines under and through a text keep their distance to its baseline and their thickness.
#[test]
fn decorations_move_with_the_glyphs() {
    for (line, offset, expected) in [
        ("underline", 1.0, [39..41, 75..77]),
        ("line-through", -6.083_333, [25..27, 61..63]),
    ] {
        // Painted like the text and in a color of its own.
        for look in [json!({}), json!({"color":"#ff0000"})] {
            let mut decoration = json!({"line":line,"offset":offset,"thickness":1});
            let look = look.as_object().unwrap().clone();
            decoration.as_object_mut().unwrap().extend(look);
            let nodes = vec![text(4.0, json!({"decoration":decoration}))];
            let raster = export(nodes, 2.0);
            // Right of the letters.
            assert_eq!(rows(&raster, 2.0, 40.0..60.0), expected, "{line}");
        }
    }
}

/// At 2x this text is one device px higher than the scene has it, and so is all that is drawn with it.
#[test]
fn every_look_of_a_line_moves_with_the_glyphs() {
    let stops = json!([[0, "#000000"], [1, "#0000ff"]]);
    let shadow = json!({"x":0,"y":3,"blur":0,"spread":0,"color":"#00aa00","inset":false});
    let looks = [
        json!({}),
        json!({"fill":{"type":"linear","angle":90,"stops":stops}}),
        json!({"textStroke":{"paint":"#ff0000","width":1,"align":"outside"},"textShadow":[shadow]}),
    ];
    for style in ["double", "dotted", "dashed", "wavy"] {
        for color in [json!({}), json!({"color":"#ff000080"})] {
            let mut d = json!({"line":"underline","offset":2,"thickness":4,"style":style});
            let color = color.as_object().unwrap().clone();
            d.as_object_mut().unwrap().extend(color);
            for look in &looks {
                let mut look = look.clone();
                look["decoration"] = d.clone();
                look["lines"] = json!([{"text":"Hg","x":0,"y":15,"width":60,"gaps":[[8, 19.5]]}]);
                let nodes = || vec![text(4.0, look.clone())];
                let [moved, scene] = [export(nodes(), 2.0), viewed(nodes(), 2.0)];
                let row = 4 * moved.width as usize;
                let apart = moved.rgba.iter().zip(&scene.rgba[row..]);
                let most = apart.map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                assert!(most <= 1, "{look}: {most}");
                assert_ne!(moved.rgba, scene.rgba);
            }
        }
    }
}

/// Whole and fractional positions, with everything that is drawn with a text.
/// A paint, an outline and shadows are where the glyphs without them are.
#[test]
fn the_looks_of_a_text_move_with_its_glyphs() {
    let underline = json!({"line": "underline", "offset": 2, "thickness": 2});
    let look = |extra: Value| {
        let mut look = json!({"decoration": underline});
        let extra = extra.as_object().unwrap().clone();
        look.as_object_mut().unwrap().extend(extra);
        rows(&export(vec![text(4.0, look)], 2.0), 2.0, 10.0..25.0)
    };
    let plain = look(json!({}));
    assert_eq!((plain.len(), plain[0].end), (4, 37));
    let stops = json!([[0, "#000000"], [1, "#0000ff"]]);
    let paint = json!({"type": "linear", "angle": 90, "stops": stops});
    assert_eq!(look(json!({"fill": paint})), plain);
    let shadow =
        json!({"x": 0, "y": 0, "blur": 0, "spread": 0, "color": "#000000", "inset": false});
    let only_shadow = json!({"fill": "transparent", "textShadow": [shadow]});
    assert_eq!(look(only_shadow), plain);
    // Without the underline, which would touch it: 1 px around the glyphs is 2 device px.
    let outline = json!({"paint": "#000000", "width": 1, "align": "outside"});
    let outlined = export(vec![text(4.0, json!({"textStroke": outline}))], 2.0);
    assert_eq!(baselines(&outlined, 2.0), [39, 75]);
}

#[test]
fn up_to_scale_1_and_in_a_viewer_texts_are_where_the_scene_has_them() {
    let decoration = json!({"line":"underline","offset":1,"thickness":1});
    for top in [4.0, 4.25, 4.5, 4.7] {
        let nodes = || {
            vec![text(
                top,
                json!({"decoration":decoration.clone(),"opacity":0.7}),
            )]
        };
        for scale in [1.0, 0.75, 0.5, 0.31] {
            let same = export(nodes(), scale).rgba == viewed(nodes(), scale).rgba;
            assert!(same, "{scale}x at {top}");
        }
    }
    let plain = || vec![text(4.0, json!({}))];
    assert_eq!(baselines(&export(plain(), 1.0), 1.0), [19, 37]);
    assert_eq!(baselines(&viewed(plain(), 2.0), 2.0), [38, 74]);
}

/// A band draws what its rows need by the extents of the scene, and a line may move out of its
/// own. The letters are the tallest, and the smaller they are, the farther they move for their size.
#[test]
fn a_text_does_not_split_where_two_bands_meet() {
    let mut nodes = Vec::new();
    for (column, size) in [1.0_f32, 2.0, 3.0, 5.0, 7.0, 10.0].into_iter().enumerate() {
        for step in 0..12_u8 {
            // A quarter px lower each, around the seams at 20 and 40 px.
            let top = f32::from(step) * (4.0 + 0.25) + 2.0;
            let bounds = [column as f32 * 16.0, top, 16.0, size];
            let baseline = (size * 0.9).round();
            let look = json!({"fontId":"noto","fill":"#000000","fontSize":size,"lineHeight":size.max(1.0),
                "lines":[{"text":"Ẫ","x":0,"y":baseline,"width":size}]});
            nodes.push(node(
                &format!("{column}-{step}"),
                None,
                "text",
                bounds,
                look,
            ));
        }
    }
    let scene: PaintScene = serde_json::from_value(scene(nodes)).unwrap();
    with_font(|fonts| {
        for scale in [1.25, 2.0, 3.0] {
            let options = scaled(scale);
            let single = render(&scene, fonts, &options).unwrap();
            // Bands of 40 rows: 8 of the 48 are for the reach of shadows.
            let bands = Bands {
                single_pass: 0,
                pixels: u64::from(single.width) * 48,
                span: u64::MAX,
                redraw: u64::MAX,
            };
            let banded = render_png_with(&scene, fonts, &options, usize::MAX, bands).unwrap();
            let mut reader = png::Decoder::new(std::io::Cursor::new(banded.png))
                .read_info()
                .unwrap();
            let mut straight = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut straight).unwrap();
            // Black text: its alpha says it all.
            let pairs = single.rgba.chunks(4).zip(straight.chunks(4));
            let worst = pairs.map(|(a, b)| a[3].abs_diff(b[3])).max().unwrap();
            assert!(worst <= 2, "{scale}x: {worst}");
        }
    });
}
