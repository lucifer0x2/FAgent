//! Task 57: exports above 16 Mpx are drawn in row bands and streamed into one PNG. Banded
//! pixels match the single pass across seams; targets up to 16 Mpx keep today's bytes.
use super::bands::{band_rows, shadow_pad, Bands, Plan, BANDS};
use super::{render, render_png, render_png_with};
use fagent_paint_core::{
    encode_png, PaintScene, RenderOptions, ResourceBytes, Resources, PNG_BYTES_EXCEEDED,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::io::Cursor;

const FONT: &[u8] = include_bytes!("../../../renderer/fonts/NotoSans.ttf");

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// A 4×3 image with opaque, translucent and colored pixels.
fn image() -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 4, 3);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let data = [
        255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 250, 200, 0, 255,
    ]
    .repeat(3);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&data).unwrap();
    drop(writer);
    out
}

fn node(id: &str, parent: Option<&str>, kind: &str, b: [f32; 4], extra: Value) -> Value {
    let mut n = json!({"id":id,"parentId":parent,"kind":kind,
        "bounds":{"x":b[0],"y":b[1],"width":b[2],"height":b[3]},"lines":[],"fontId":null,
        "fontSize":16,"lineHeight":24,"fill":"#4682b4","assetId":null,"fit":"cover","opacity":1,
        "clip":false,"radius":6,"crop":null});
    for (k, v) in extra.as_object().unwrap() {
        n[k] = v.clone();
    }
    n
}

fn text(id: &str, parent: &str, y: f32, line: &str) -> Value {
    node(
        id,
        Some(parent),
        "text",
        [8.0, y, 100.0, 44.0],
        json!({"fontId":"noto","fill":"#183860","fontSize":15,"lineHeight":20,
            "lines":[{"text":line,"x":0,"y":16,"width":90},{"text":"fj Ag","x":0,"y":36,"width":40}]}),
    )
}

fn stroke() -> Value {
    json!({"align":"center","width":[2,3,2,3],"color":["#223344","#aa3344","#223344","#aa3344"]})
}

/// A `width`×`height` scene whose nodes, blurred drop and inner shadows straddle band seams:
/// fills, radii, strokes, text, an image, gradients, group opacity and clips.
fn scene(width: f32, height: f32) -> Value {
    let gradient = json!({"type":"linear","angle":80,"stops":[[0,"#ffeeddff"],[1,"#2255dd88"]]});
    let nodes = json!([
        node(
            "bg",
            None,
            "frame",
            [0.0, 0.0, width, height],
            json!({"clip":true,"radius":0,"fill":gradient})
        ),
        node(
            "card",
            Some("bg"),
            "frame",
            [6.0, 18.0, 108.0, 86.0],
            json!({"clip":true,"opacity":0.8,"radius":12,
            "fill":"#fafafa","stroke":stroke(),
            "shadow":[{"x":2,"y":5,"blur":12,"spread":1,"color":"#15273899","inset":false}]})
        ),
        text("label", "card", 30.0, "Café seam"),
        node(
            "photo",
            Some("card"),
            "image",
            [50.0, 44.0, 60.0, 50.0],
            json!({"assetId":"img","fill":"transparent"})
        ),
        node(
            "well",
            Some("bg"),
            "rectangle",
            [10.0, 112.0, 100.0, 80.0],
            json!({"radius":[4,16,4,16],
            "fill":"#e0f0ff","stroke":stroke(),
            "shadow":[{"x":0,"y":4,"blur":10,"spread":2,"color":"#00336680","inset":true},
                      {"x":-3,"y":6,"blur":8,"spread":0,"color":"#33000066","inset":false}]})
        ),
        node(
            "strip",
            Some("bg"),
            "frame",
            [0.0, 196.0, width, 64.0],
            json!({"clip":true,"radius":0,
            "fill":{"type":"linear","angle":0,"stops":[[0,"#ff000080"],[1,"#00ff0080"]]}})
        ),
        node(
            "over",
            Some("strip"),
            "rectangle",
            [-10.0, 216.0, 80.0, 70.0],
            json!({"opacity":0.5,"fill":"#202080",
            "shadow":[{"x":0,"y":0,"blur":6,"spread":0,"color":"#000000aa","inset":false}]})
        ),
        text("tail", "bg", 250.0, "Band tail"),
    ]);
    json!({"schemaVersion":1,"coordinateSpace":"frame-local",
        "provenance":{"projectId":"p","revision":1,"frameId":"f","viewport":{"width":width,"height":height},
            "theme":"default","state":"default","sceneVersion":"scene-3","rendererVersion":"web-4",
            "sourceSceneKey":"key","fontManifestHash":"fonts","assetManifestHash":"assets"},
        "nodes":nodes,
        "fonts":[{"id":"noto","family":"Noto","weight":400,"style":"normal","hash":sha(FONT),"url":"unused"}],
        "assets":[{"id":"img","mediaType":"image/png","hash":sha(&image()),"url":"unused"}],
        "diagnostics":[]})
}

fn parse(v: Value) -> PaintScene {
    serde_json::from_value(v).unwrap()
}

/// Runs `f` with the font and image of [`scene`] as strict resources.
fn with_resources<T>(f: impl FnOnce(&Resources<'_>) -> T) -> T {
    let (font_hash, png) = (sha(FONT), image());
    let image_hash = sha(&png);
    let mut r = Resources::default();
    r.fonts.insert(
        "noto".into(),
        ResourceBytes {
            hash: &font_hash,
            bytes: FONT,
        },
    );
    r.assets.insert(
        "img".into(),
        ResourceBytes {
            hash: &image_hash,
            bytes: &png,
        },
    );
    f(&r)
}

fn scaled(scale: f64) -> RenderOptions<'static> {
    RenderOptions {
        scale,
        ..Default::default()
    }
}

/// Straight-alpha RGBA8 and size of a PNG.
fn decode(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

/// Largest channel difference and the number of pixels that differ at all.
fn diff(a: &[u8], b: &[u8]) -> (u8, usize) {
    assert_eq!(a.len(), b.len());
    let mut worst = (0, 0);
    for (x, y) in a.chunks(4).zip(b.chunks(4)) {
        let d = x
            .iter()
            .zip(y)
            .map(|(p, q)| p.abs_diff(*q))
            .max()
            .unwrap_or(0);
        worst = (worst.0.max(d), worst.1 + usize::from(d > 0));
    }
    worst
}

/// Banded pixels against one pass for several band heights: with blurred shadows drawn whole
/// (the default) and, for the record, with only the fallback overlap (`span` 0). Drawn whole,
/// only a few antialiased edge pixels differ (float rounding of translated outlines).
#[test]
fn banded_pixels_match_the_single_pass_across_seams() {
    let mut smooth = scene(120.0, 300.0);
    for node in smooth["nodes"].as_array_mut().unwrap() {
        if node["radius"] != 0 {
            node["cornerSmoothing"] = json!(1);
        }
    }
    for scene in [scene(120.0, 300.0), smooth] {
        bands_match_the_single_pass(&parse(scene));
    }
}

fn bands_match_the_single_pass(s: &PaintScene) {
    let o = scaled(2.0);
    let pad = shadow_pad(s, 2.0);
    assert_eq!(pad, 40, "blur 12 at 2x reaches 36 rows");
    with_resources(|r| {
        let single = decode(&encode_png(&render(s, r, &o).unwrap()).unwrap());
        assert_eq!((single.0, single.1), (240, 600));
        let mut worst = [(0, 0); 2];
        for (mode, span) in [u64::MAX, 0].into_iter().enumerate() {
            for rows in [80, 120, 200, 520] {
                let bands = Bands {
                    single_pass: 0,
                    pixels: 240 * (rows + 2 * u64::from(pad)),
                    span,
                    redraw: u64::MAX,
                };
                let banded = render_png_with(s, r, &o, usize::MAX, bands).unwrap();
                assert_eq!((banded.width, banded.height), (240, 600));
                let decoded = decode(&banded.png);
                assert_eq!((decoded.0, decoded.1), (240, 600));
                let (max, count) = diff(&decoded.2, &single.2);
                worst[mode] = (worst[mode].0.max(max), worst[mode].1.max(count));
            }
        }
        println!(
            "seam max channel diff (differing px of 144,000): whole shadows {:?}, overlap only {:?}",
            worst[0], worst[1]
        );
        assert!(worst[0].0 <= 2 && worst[0].1 <= 16, "{:?}", worst[0]);
        assert!(worst[1].0 <= 8, "fallback {:?}", worst[1]);
    });
}

/// Tiles, and gradients around, along and across a line, go on over a seam at fractional scales.
#[test]
fn every_paint_goes_on_across_the_seams_of_bands() {
    let stops = json!([[0, "#ff2d55"], [0.5, "#ffcc0080"], [1, "#1d4ed8"]]);
    let paints = [
        json!({"type":"image","assetId":"img","fit":"tile","scale":3.7}),
        json!({"type":"image","assetId":"img"}),
        json!({"type":"image","assetId":"img","fit":"contain"}),
        json!({"type":"conic","angle":20,"center":[0.4,0.55],"stops":stops}),
        json!({"type":"diamond","angle":33,"center":[0.4,0.55],"stops":stops}),
        json!({"type":"radial","angle":33,"radius":[70,25],"stops":stops}),
        json!({"type":"linear","from":[0.1,0.1],"to":[0.7,0.9],"stops":stops}),
        json!({"type":"noise","size":1.3,"colors":["#ff2d55","#1d4ed880"]}),
        json!({"type":"mesh","points":[[0,0,"#ff2d55"],[1,0.3,"#ffcc0080"],[0.4,1,"#1d4ed8"]]}),
        json!({"type":"pattern","nodeId":"tile","scale":1.37,"gap":2.2,"offset":"column"}),
    ];
    for paint in paints {
        let mut s = scene(120.0, 300.0);
        let look = json!({"radius":14,"fill":"transparent","extraFills":[paint]});
        let tile = json!({"fill":"#1d4ed8","radius":5,"opacity":0});
        s["nodes"] = json!([
            node("a", None, "rectangle", [7.3, 5.1, 100.0, 281.0], look),
            node(
                "tile",
                Some("a"),
                "rectangle",
                [40.0, 40.0, 17.0, 13.0],
                tile
            )
        ]);
        let s = parse(s);
        for scale in [1.0, 1.3, 2.0] {
            let o = scaled(scale);
            with_resources(|r| {
                let single = decode(&encode_png(&render(&s, r, &o).unwrap()).unwrap());
                let bands = Bands {
                    single_pass: 0,
                    pixels: u64::from(single.0) * 60,
                    span: u64::MAX,
                    redraw: u64::MAX,
                };
                let banded = render_png_with(&s, r, &o, usize::MAX, bands).unwrap();
                let (most, count) = diff(&decode(&banded.png).2, &single.2);
                println!("{paint} at {scale}: {most} of 255, {count} pixels");
                assert!(most <= 2, "{paint} at {scale}: {most}, {count} pixels");
            });
        }
    }
}

/// The pictures of effects are made once, before the first band, and every band draws those.
/// Frames that only clip, a node and fills in them that blend, and a shadow with a mode over the seams.
#[test]
fn what_blends_is_the_same_in_bands_and_in_one_pass() {
    let mut v = scene(120.0, 300.0);
    let clip = |id: &str, parent: &str, b: [f32; 4]| {
        let look = json!({"clip":true,"radius":18,"fill":"transparent"});
        node(id, Some(parent), "frame", b, look)
    };
    let solid = |color: &str, mode: &str| json!({"type":"solid","color":color,"blendMode":mode});
    let shadow =
        json!([{"y":6,"blur":9,"color":"#d0208090","blendMode":"multiply","showBehind":true}]);
    let more = [
        clip("outer", "bg", [7.0, 10.0, 100.0, 280.0]),
        clip("inner", "outer", [15.0, 17.0, 105.0, 250.0]),
        node(
            "ink",
            Some("inner"),
            "rectangle",
            [10.0, 30.0, 60.0, 230.0],
            json!({"fill":"#ffcc00","blendMode":"difference"}),
        ),
        node(
            "list",
            Some("inner"),
            "rectangle",
            [55.0, 45.0, 45.0, 190.0],
            json!({"fill":"#ffffff60","shadow":shadow,
                "extraFills":[solid("#38c5b0", "multiply"), solid("#ff5a36", "soft-light")]}),
        ),
    ];
    v["nodes"].as_array_mut().unwrap().extend(more);
    let blended = parse(v.clone());
    bands_match_the_single_pass(&blended);
    for node in v["nodes"].as_array_mut().unwrap() {
        node.as_object_mut().unwrap().remove("blendMode");
    }
    let plain = parse(v);
    with_resources(|r| {
        let of = |s: &PaintScene| render(s, r, &scaled(1.0)).unwrap().rgba;
        let (_, apart) = diff(&of(&plain), &of(&blended));
        assert!(apart > 5_000, "{apart}: it blends");
    });
}

/// A fade over a card, a blurred mask and one by its luminance, which is a picture, over the seams.
#[test]
fn masks_are_the_same_in_bands_and_in_one_pass() {
    let mut v = scene(120.0, 300.0);
    let fade = json!({"type":"linear","angle":180,"stops":[[0,"#000"],[0.4,"#0006"],[1,"#000f"]]});
    let mask = |id: &str, bounds: [f32; 4], look: Value| {
        let mut mask = node(id, Some("bg"), "rectangle", bounds, look);
        if mask.get("isMask").is_none() {
            mask["isMask"] = json!("alpha");
        }
        mask
    };
    let nodes = v["nodes"].as_array_mut().unwrap();
    nodes[1]["mask"] = fade;
    let soft = json!({"fill":"#fff","radius":30,"effects":[{"type":"blur","radius":4}]});
    nodes.insert(4, mask("soft", [14.0, 100.0, 90.0, 130.0], soft));
    let photo = json!({"assetId":"img","fit":"cover","fill":"#ffffff60","isMask":"luminance"});
    let at = nodes.iter().position(|n| n["id"] == "tail").unwrap();
    nodes.insert(at, mask("photo-mask", [4.0, 210.0, 110.0, 84.0], photo));
    nodes[at]["kind"] = json!("image");
    nodes.push(node(
        "under",
        Some("bg"),
        "rectangle",
        [0.0, 200.0, 120.0, 90.0],
        json!({"fill":"#ff5a36","shadow":[{"y":2,"blur":8,"color":"#000"}]}),
    ));
    let masked = parse(v.clone());
    bands_match_the_single_pass(&masked);
    for node in v["nodes"].as_array_mut().unwrap() {
        let look = node.as_object_mut().unwrap();
        look.remove("mask");
        look.remove("isMask");
    }
    let plain = parse(v);
    with_resources(|r| {
        let of = |s: &PaintScene| render(s, r, &scaled(1.0)).unwrap().rgba;
        let (_, apart) = diff(&of(&plain), &of(&masked));
        assert!(apart > 10_000, "{apart}: something is masked");
    });
}

#[test]
fn effects_are_the_same_in_bands_and_in_one_pass() {
    let blurred = |radius: f32| json!([{"type":"blur","radius":radius}]);
    let glass = |id: &str, bounds: [f32; 4], radius: f32| {
        let effects = json!([{"type":"backdrop-blur","radius":radius}]);
        let look = json!({"fill":"#ffffff50","radius":0,"effects":effects});
        node(id, Some("bg"), "frame", bounds, look)
    };
    let mut v = scene(120.0, 300.0);
    let plain = parse(v.clone());
    let nodes = v["nodes"].as_array_mut().unwrap();
    nodes[4]["effects"] = blurred(3.0);
    // Over the photo and every seam, and at the edge of the frame.
    nodes.push(glass("tall", [30.0, 20.0, 50.0, 240.0], 7.0));
    nodes.push(glass("bottom", [0.0, 262.0, 120.0, 38.0], 14.0));
    let mut pane = glass("pane", [84.0, 30.0, 30.0, 200.0], 1.0);
    pane["effects"] = json!([{"type":"glass"}]);
    let mut growing = glass("growing", [4.0, 30.0, 22.0, 200.0], 1.0);
    growing["effects"] = json!([{"type":"backdrop-blur","radius":[0, 9]}]);
    nodes.extend([pane, growing]);
    let s = parse(v);
    let o = scaled(2.0);
    with_resources(|r| {
        let pixels = |s: &PaintScene| encode_png(&render(s, r, &o).unwrap()).unwrap();
        let single = decode(&pixels(&s));
        assert!(diff(&single.2, &decode(&pixels(&plain)).2).1 > 40_000);
        for rows in [80, 120, 200, 520] {
            let bands = Bands {
                single_pass: 0,
                pixels: 240 * (rows + 2 * u64::from(shadow_pad(&s, 2.0))),
                span: u64::MAX,
                redraw: u64::MAX,
            };
            let banded = render_png_with(&s, r, &o, usize::MAX, bands).unwrap();
            let (most, count) = diff(&decode(&banded.png).2, &single.2);
            assert!(
                most <= 2 && count <= 16,
                "{rows} rows: {most}, {count} pixels"
            );
        }
        // Making them can be stopped, before each one.
        let checks = |s: &PaintScene, most: usize| {
            let asked = Cell::new(0);
            let cancelled = || {
                asked.set(asked.get() + 1);
                asked.get() > most
            };
            let options = RenderOptions {
                cancelled: Some(&cancelled),
                ..scaled(2.0)
            };
            (render(s, r, &options).is_ok(), asked.get())
        };
        let mut bare = s.clone();
        bare.nodes.iter_mut().for_each(|n| n.effects.clear());
        let (_, before) = checks(&bare, usize::MAX);
        let (_, all) = checks(&s, usize::MAX);
        assert_eq!(all, before + 5);
        assert!((0..all).all(|most| checks(&s, most) == (false, most + 1)));
    });
}

/// Made before the first band like those of blurs, though they are as fine as its pixels.
#[test]
fn made_textures_are_the_same_in_bands_and_in_one_pass() {
    let effects = [
        json!({"type":"texture","size":6,"radius":14}),
        json!({"type":"halftone","size":7}),
        json!({"type":"dither","size":3}),
    ];
    for effect in effects {
        let mut v = scene(120.0, 300.0);
        let look = json!({"fill":"#ffcc00","effects":[effect]});
        let parts = v["nodes"].as_array_mut().unwrap();
        parts.push(node(
            "rough",
            Some("bg"),
            "rectangle",
            [20.0, 20.0, 80.0, 250.0],
            look,
        ));
        same_in_bands(std::mem::take(parts));
    }
}

/// Paints, an outline that lets something through and soft shadows of a text whose lines leave its
/// box, and a painted ring, are drawn in bands as in one pass.
#[test]
fn a_dressed_text_goes_on_across_the_seams_of_bands() {
    let stops = json!([[0, "#ff2d55"], [0.5, "#ffcc0080"], [1, "#1d4ed8"]]);
    let conic = json!({"type":"conic","center":[0.4,0.55],"stops":stops});
    let diamond = json!({"type":"diamond","angle":33,"stops":stops});
    let line = |i: usize| json!({"text":"Åg WÅ","x":0,"y":44 + 52 * i,"width":110});
    let lines: Vec<_> = (0..5).map(line).collect();
    let look = json!({"fontId":"noto","fontSize":40,"lineHeight":52,"radius":0,"fill":conic,
        "lines":lines,"textStroke":{"paint":diamond,"width":3,"align":"outside"},
        "textShadow":[{"x":2,"y":9,"blur":14,"color":"#13182acc"},{"x":-3,"y":2,"color":"#7a2ad080"}]});
    let ring = json!({"fill":"transparent","radius":14,"stroke":{"color":["#888","#888","#888","#888"],
        "paint":diamond,"width":[6,6,6,6],"align":"inside"}});
    let mut s = scene(120.0, 300.0);
    s["nodes"] = json!([
        node(
            "back",
            None,
            "frame",
            [0.0, 0.0, 120.0, 300.0],
            json!({"fill":"#fff","radius":0})
        ),
        node(
            "ring",
            Some("back"),
            "rectangle",
            [3.3, 5.1, 113.0, 281.0],
            ring
        ),
        node("text", Some("back"), "text", [6.0, 8.0, 110.0, 30.0], look),
    ]);
    let s = parse(s);
    for scale in [1.0, 1.3, 2.0] {
        let o = scaled(scale);
        with_resources(|r| {
            let single = decode(&encode_png(&render(&s, r, &o).unwrap()).unwrap());
            let bands = Bands {
                single_pass: 0,
                pixels: u64::from(single.0) * 60,
                span: u64::MAX,
                redraw: u64::MAX,
            };
            let banded = render_png_with(&s, r, &o, usize::MAX, bands).unwrap();
            let (most, count) = diff(&decode(&banded.png).2, &single.2);
            println!("dressed at {scale}: {most} of 255, {count} pixels");
            assert!(most <= 2, "{scale}: {most}, {count} pixels");
        });
    }
}

/// `nodes` on a white sheet are the same picture in bands of 60 rows as in one pass, to 2 of 255.
/// Returns the largest difference.
fn same_in_bands(nodes: Vec<Value>) -> u8 {
    let mut largest = 0;
    let mut s = scene(120.0, 300.0);
    let page = json!({"fill":"#fff","radius":0});
    let page = node("back", None, "frame", [0.0, 0.0, 120.0, 300.0], page);
    s["nodes"] = json!([vec![page], nodes].concat());
    let s = parse(s);
    for scale in [1.0, 1.3, 2.0] {
        let o = scaled(scale);
        with_resources(|r| {
            let single = decode(&encode_png(&render(&s, r, &o).unwrap()).unwrap());
            let bands = Bands {
                single_pass: 0,
                pixels: u64::from(single.0) * 60,
                span: u64::MAX,
                redraw: u64::MAX,
            };
            let banded = render_png_with(&s, r, &o, usize::MAX, bands).unwrap();
            let (most, count) = diff(&decode(&banded.png).2, &single.2);
            assert!(most <= 2, "{scale}: {most}, {count} pixels");
            largest = largest.max(most);
        });
    }
    largest
}

/// A text with its box at `y` and a line of this `style` that is `offset` from its baseline.
fn lined(style: &str, y: f32, offset: f64, shadows: Value) -> Value {
    let line = json!({"text":"jagged","x":0,"y":30,"width":100,"gaps":[[12,40]]});
    let d = json!({"line":"underline","style":style,"offset":offset,"thickness":7,
        "color":"#e11d48cc"});
    let look = json!({"fontId":"noto","fontSize":32,"lineHeight":40,"radius":0,"fill":"#123456",
        "fontVariations":{"wdth":75},"lines":[line],"decoration":d,"textShadow":shadows});
    node(style, Some("back"), "text", [6.0, y, 110.0, 40.0], look)
}

/// Further away than the room that every text has around it.
#[test]
fn far_underlines_go_on_across_the_seams_of_bands() {
    same_in_bands(vec![
        lined("double", 3.0, 86.3, json!([])),
        lined("dotted", 69.0, 86.3, json!([])),
        lined("dashed", 135.0, 86.3, json!([])),
        lined("wavy", 201.0, -60.7, json!([])),
    ]);
}

/// So does what such a line casts, which a band has to hold whole.
#[test]
fn the_shadow_of_a_far_underline_lies_whole_in_a_band() {
    let soft = json!([{"x":0,"y":4,"blur":12,"color":"#13182a"}]);
    same_in_bands(vec![lined("wavy", 3.0, 150.0, soft)]);
}

/// Icons whose shadows reach further than their boxes, with painted strokes, and boxes with long
/// dash patterns.
#[test]
fn shadows_of_vectors_and_dashes_go_on_across_the_seams_of_bands() {
    let stops = json!([[0, "#ff2d55"], [0.5, "#ffcc0080"], [1, "#1d4ed8"]]);
    let shadow =
        json!([{"x":2,"y":9,"blur":14,"color":"#13182acc"},{"x":-3,"y":2,"color":"#7a2ad080"}]);
    // Its ink goes on for three times the height of its box.
    let icon = json!({"radius":0,"fill":"transparent","vector":{"viewBox":[0,0,24,24],"shadow":shadow,
        "stroke":{"color":{"type":"conic","stops":stops},"width":3,"dash":[6,2,1,2],"cap":"butt"},
        "parts":[{"d":"M4 2h16v60l-16-9z"},{"d":"M8 8h8v8H8z","fill":"#1d4ed880"}]}});
    let ring = json!({"radius":14,"cornerSmoothing":0.6,"stroke":{
        "color":["#888","#888","#888","#888"],"width":[6,6,6,6],"align":"inside",
        "dash":[9,8],"dashes":[9,8,1,8],"cap":"round","dashOffset":-4}});
    let bounds = [3.3, 5.1, 113.0, 281.0];
    same_in_bands(vec![
        node("ring", Some("back"), "rectangle", bounds, ring),
        node(
            "icon",
            Some("back"),
            "vector",
            [15.0, 20.5, 90.0, 90.0],
            icon,
        ),
    ]);
}

/// Shapes in layers of their own, a tapered line and a text on a path, all far beyond their boxes.
#[test]
fn joined_shapes_and_texts_on_a_path_go_on_across_the_seams_of_bands() {
    let shadow = json!([{"x":2,"y":9,"blur":14,"color":"#13182acc"}]);
    let sweep = json!({"type":"linear","stops":[[0, "#ff2d55"], [1, "#1d4ed880"]]});
    let shape = json!({"radius":0,"fill":"transparent","vector":{"viewBox":[0,0,24,24],"shadow":shadow,"fill":sweep,
        "parts":[{"d":"M2 2h20v60l-18 9z"},{"d":"M12 0c30 20-30 40 0 60h20v-60z","op":"exclude"},
            {"d":"M0 20h30v4h-30z","op":"subtract"}]}});
    let line = json!({"radius":0,"fill":"transparent","vector":{"viewBox":[0,0,24,24],"shadow":shadow,
        "stroke":{"color":"#0f766e","width":6,"taper":[0.1, 1]},"parts":[{"d":"M2 2C40 20-20 40 20 70"}]}});
    let words = json!([{"text":"Down and down and on","x":0,"y":30,"width":330}]);
    let path = json!({"path":"M10 0C120 60-40 160 90 280","offset":0,"bounds":{"x":10,"y":0,"width":80,"height":280}});
    let text = json!({"fontId":"noto","fontSize":32,"lineHeight":40,"radius":0,"fill":"#123456","lines":words,
        "textShadow":shadow,"textPath":path});
    let place = |id: &str, kind: &str, x: f32, look: Value| {
        node(id, Some("back"), kind, [x, 10.5, 60.0, 60.0], look)
    };
    same_in_bands(vec![
        place("shape", "vector", 4.3, shape),
        place("line", "vector", 40.0, line),
        place("text", "text", 6.0, text),
    ]);
}

/// A band grows to hold every blurred shadow reaching its rows, and falls back to the blur
/// overlap past its span.
#[test]
fn a_band_holds_its_blurred_shadows_whole_within_its_span() {
    let s = parse(scene(120.0, 300.0));
    let whole = Plan::new(
        &s,
        2.0,
        (240, 600),
        Bands {
            single_pass: 0,
            pixels: 240 * 200,
            span: u64::MAX,
            redraw: u64::MAX,
        },
    )
    .unwrap();
    // Kept rows 0..120 meet the card (y 18..104 css) whose shadow reaches 18 - 39 css.
    let (top, bottom, keep) = whole.band(0);
    assert_eq!((top, keep), (0, 120));
    assert!(
        bottom >= ((104.0 + 5.0 + 1.0 + 36.0 + 1.0) * 2.0) as u32,
        "{bottom}"
    );
    let (top, _, _) = whole.band(240);
    assert!(top % 4 == 0 && top <= 2 * (112 - 6 - 30 - 1), "{top}");
    let fallback = Plan::new(
        &s,
        2.0,
        (240, 600),
        Bands {
            single_pass: 0,
            pixels: 240 * 200,
            span: 0,
            redraw: u64::MAX,
        },
    )
    .unwrap();
    assert_eq!(fallback.band(240), (200, 400, 120));
    assert_eq!(fallback.band(480), (440, 600, 120));
}

/// Up to 16 Mpx nothing changes: one pass, `encode_png(render())` byte for byte.
#[test]
fn targets_up_to_16_mpx_keep_the_single_pass_bytes() {
    with_resources(|r| {
        for (scale, size) in [
            (1.0, (120.0, 300.0)),
            (2.4, (120.0, 300.0)),
            (1.0, (40.0, 30.0)),
        ] {
            let s = parse(scene(size.0, size.1));
            let o = scaled(scale);
            let expected = encode_png(&render(&s, r, &o).unwrap()).unwrap();
            let png = render_png(&s, r, &o, usize::MAX).unwrap();
            assert_eq!(png.png, expected, "scale {scale}");
            assert_eq!(png.draw.drawn_lines, 4);
            assert_eq!(png.readiness.len(), 2);
        }
    });
}

#[test]
fn a_target_taller_than_u16_renders_and_one_wider_fails_the_budget() {
    let mut tall = json!({"schemaVersion":1,"coordinateSpace":"frame-local",
        "provenance":{"projectId":"p","revision":1,"frameId":"f","viewport":{"width":50,"height":35000},
            "theme":"default","state":"default","sceneVersion":"scene-3","rendererVersion":"web-4",
            "sourceSceneKey":"key","fontManifestHash":"fonts","assetManifestHash":"assets"},
        "nodes":[node("top", None, "rectangle", [0.0, 0.0, 50.0, 10.0], json!({"radius":0,"fill":"#ff0000"})),
                 node("end", None, "rectangle", [0.0, 34990.0, 50.0, 10.0], json!({"radius":0,"fill":"#0000ff"}))],
        "fonts":[],"assets":[],"diagnostics":[]});
    let r = Resources::default();
    let png = render_png(&parse(tall.clone()), &r, &scaled(2.0), usize::MAX).unwrap();
    let (width, height, rgba) = decode(&png.png);
    assert_eq!((width, height), (100, 70_000));
    let px = |y: usize| &rgba[y * 400..y * 400 + 4];
    assert_eq!(px(0), [255, 0, 0, 255]);
    assert_eq!(px(35_000), [0, 0, 0, 0]);
    assert_eq!(px(69_999), [0, 0, 255, 255]);
    tall["provenance"]["viewport"] = json!({"width":65_536,"height":1});
    tall["nodes"] = json!([]);
    let error = render_png(&parse(tall), &r, &scaled(1.0), usize::MAX).unwrap_err();
    assert_eq!(error.code, "PIXEL_BUDGET");
}

#[test]
fn bands_fit_their_budget_and_overlaps_cover_the_blur() {
    let fits = |width: u32, rows: u32, pad: u32| {
        u64::from(rows + 2 * pad) * u64::from(width) <= BANDS.span
            && rows + 2 * pad <= u32::from(u16::MAX)
    };
    for (width, pad) in [(2880, 40), (4000, 24), (100, 4), (65_535, 8), (60_000, 100)] {
        let rows = band_rows(width, BANDS, pad).unwrap();
        assert_eq!(rows % 4, 0);
        assert!(rows >= 4 && fits(width, rows, pad), "{width} {pad} {rows}");
        let budget_rows = BANDS.pixels / u64::from(width);
        if budget_rows >= u64::from(4 * pad) {
            assert!(rows >= 2 * pad);
            assert!(u64::from(rows + 2 * pad) * u64::from(width) <= BANDS.pixels);
        }
    }
    // A wide target keeps fewer rows rather than outgrow the span (it used to keep 2 × pad).
    assert_eq!(band_rows(60_000, BANDS, 100), Some(64));
    // The widest blur at the largest scale: narrow targets band within the span and u16 ...
    let pad = (1.5_f64 * 1000.0 * 4.0) as u32 + 4;
    for width in [1, 100, 1_000] {
        let rows = band_rows(width, BANDS, pad).unwrap();
        assert!(rows >= 4 && fits(width, rows, pad), "{width}");
    }
    // ... and a wide one cannot band at all.
    assert_eq!(band_rows(2_000, BANDS, pad), None);
    assert_eq!(band_rows(65_535, BANDS, 124), None);
    let mut s = scene(120.0, 300.0);
    assert_eq!(
        shadow_pad(&parse(s.clone()), 1.0),
        24,
        "ceil(18) + 4, in strips"
    );
    for n in s["nodes"].as_array_mut().unwrap() {
        n["shadow"] = json!([]);
    }
    assert_eq!(shadow_pad(&parse(s), 4.0), 4);
}

/// A wide target whose blur needs bands past the span fails up front with `PIXEL_BUDGET`
/// instead of drawing an over-budget band.
#[test]
fn a_wide_target_with_a_huge_blur_fails_the_budget_before_drawing() {
    let mut v = scene(16_000.0, 1_001.0);
    v["nodes"][1]["shadow"][0]["blur"] = json!(1000);
    let s = parse(v);
    let o = RenderOptions {
        max_pixels: 64_000_000,
        ..Default::default()
    };
    with_resources(|r| {
        let error = render_png(&s, r, &o, usize::MAX).unwrap_err();
        assert_eq!(error.code, "PIXEL_BUDGET");
        assert!(error.message.contains("blur"), "{}", error.message);
    });
}

/// A wide target whose fallback bands keep one strip each would redraw its overlaps dozens
/// of times: the plan fails before drawing instead of running into the job timeout.
#[test]
fn thin_fallback_bands_fail_before_drawing() {
    // 13,000 × 4,800 device px at 4x, the card's blur 100 needs a 604-row overlap.
    let mut v = scene(3250.0, 1200.0);
    v["nodes"][1]["shadow"][0]["blur"] = json!(100);
    let s = parse(v);
    assert_eq!(shadow_pad(&s, 4.0), 604);
    assert_eq!(band_rows(13_000, BANDS, 604), Some(20));
    let error = Plan::new(&s, 4.0, (13_000, 4_800), BANDS).err().unwrap();
    assert_eq!(error.code, "PIXEL_BUDGET");
    assert!(error.message.contains("blur"), "{}", error.message);
    // Without the over-wide blur the same target bands within the bound.
    let plan = Plan::new(&parse(scene(3250.0, 1200.0)), 4.0, (13_000, 4_800), BANDS).unwrap();
    assert!(plan.drawn() <= 4 * 13_000 * 4_800, "{}", plan.drawn());
}

/// Shadows that `shadow.rs` never blurs add no overlap: on a hidden node, or with an empty
/// source rectangle.
#[test]
fn hidden_and_empty_shadows_add_no_overlap() {
    let wide = |hide: bool| {
        let mut v = scene(16_000.0, 1_001.0);
        v["nodes"][1]["shadow"][0]["blur"] = json!(1000);
        v["nodes"][1]["hidden"] = json!(hide);
        let mut empty = node(
            "empty",
            Some("bg"),
            "rectangle",
            [10.0, 500.0, 50.0, 0.0],
            json!({}),
        );
        empty["shadow"] =
            json!([{"x":0,"y":0,"blur":1000,"spread":0,"color":"#000","inset":false}]);
        v["nodes"].as_array_mut().unwrap().push(empty);
        parse(v)
    };
    let mut without = scene(16_000.0, 1_001.0);
    without["nodes"][1]["shadow"] = json!([]);
    let pad = shadow_pad(&parse(without), 1.0);
    assert_eq!(shadow_pad(&wide(true), 1.0), pad);
    assert!(Plan::new(&wide(true), 1.0, (16_000, 1_001), BANDS).is_ok());
    // Visible, the same blur still cannot band at this width.
    assert!(shadow_pad(&wide(false), 1.0) > pad);
    assert!(Plan::new(&wide(false), 1.0, (16_000, 1_001), BANDS).is_err());
}

/// Cancelling at any check, including the one before each band, ends with CANCELLED.
#[test]
fn a_banded_export_cancels_between_bands() {
    let s = parse(scene(120.0, 300.0));
    let bands = Bands {
        single_pass: 0,
        pixels: 240 * 160,
        span: u64::MAX,
        redraw: u64::MAX,
    };
    with_resources(|r| {
        let calls = Cell::new(0);
        let count = || {
            calls.set(calls.get() + 1);
            false
        };
        let o = RenderOptions {
            scale: 2.0,
            cancelled: Some(&count),
            ..Default::default()
        };
        render_png_with(&s, r, &o, usize::MAX, bands).unwrap();
        let total = calls.get();
        assert!(total > 20, "{total} checks");
        for after in (0..total).rev().step_by(3) {
            let seen = Cell::new(0);
            let cancel = || {
                seen.set(seen.get() + 1);
                seen.get() > after
            };
            let o = RenderOptions {
                scale: 2.0,
                cancelled: Some(&cancel),
                ..Default::default()
            };
            let error = render_png_with(&s, r, &o, usize::MAX, bands).unwrap_err();
            assert_eq!(error.code, "CANCELLED", "after {after} of {total}");
        }
    });
}

#[test]
fn the_byte_cap_fails_both_paths_with_the_budget_message() {
    let s = parse(scene(120.0, 300.0));
    with_resources(|r| {
        let o = scaled(2.0);
        let forced = Bands {
            single_pass: 0,
            pixels: 240 * 200,
            span: u64::MAX,
            redraw: u64::MAX,
        };
        for bands in [BANDS, forced] {
            let size = render_png_with(&s, r, &o, usize::MAX, bands)
                .unwrap()
                .png
                .len();
            assert!(render_png_with(&s, r, &o, size, bands).is_ok());
            let error = render_png_with(&s, r, &o, size / 2, bands).unwrap_err();
            assert_eq!(
                (error.code.as_str(), error.message.as_str()),
                ("PIXEL_BUDGET", PNG_BYTES_EXCEEDED)
            );
        }
    });
}

/// A 64 Mpx export (4000×16000) of repeated cards, timed in release:
/// `cargo test --release -p fagent-paint-vello --features export large_export -- --ignored --nocapture`.
#[test]
#[ignore = "release-mode timing of a 64 Mpx export"]
fn large_export_of_64_mpx_finishes_inside_the_job_timeout() {
    let mut v = scene(2000.0, 8000.0);
    let template: Vec<Value> = v["nodes"].as_array().unwrap()[1..].to_vec();
    let nodes = v["nodes"].as_array_mut().unwrap();
    for row in 0..26 {
        for col in 0..11 {
            if (row, col) == (0, 0) {
                continue;
            }
            let (dx, dy) = (col as f64 * 180.0, row as f64 * 300.0);
            for n in &template {
                let mut n = n.clone();
                n["id"] = json!(format!("{}-{row}-{col}", n["id"].as_str().unwrap()));
                if n["parentId"] != "bg" {
                    n["parentId"] =
                        json!(format!("{}-{row}-{col}", n["parentId"].as_str().unwrap()));
                }
                // Scene bounds are frame-local, so every copied node moves.
                let b = &mut n["bounds"];
                b["x"] = json!(b["x"].as_f64().unwrap() + dx);
                b["y"] = json!(b["y"].as_f64().unwrap() + dy);
                if n["id"].as_str().unwrap().starts_with("strip-") {
                    n["bounds"]["width"] = json!(170);
                }
                nodes.push(n);
            }
        }
    }
    let s = parse(v);
    with_resources(|r| {
        let o = RenderOptions {
            scale: 2.0,
            max_pixels: 64_000_000,
            ..Default::default()
        };
        let started = std::time::Instant::now();
        let png = render_png(&s, r, &o, 48 * 1024 * 1024).unwrap();
        let elapsed = started.elapsed();
        println!(
            "large_export: {}x{} ({} nodes) in {:.2} s, {} PNG bytes",
            png.width,
            png.height,
            s.nodes.len(),
            elapsed.as_secs_f64(),
            png.png.len()
        );
        assert_eq!((png.width, png.height), (4000, 16000));
        assert!(elapsed.as_secs() < 45, "{elapsed:?}");
    });
}

/// Turned and repeated cards with shadows, blurs and what is behind them, over every seam. Upright and once, no
/// shadow would reach further than a band or two.
#[test]
fn turned_nodes_are_the_same_in_bands_and_in_one_pass() {
    let shadow = json!([{"x":3,"y":2,"blur":18,"color":"#000000f0"}]);
    let more = vec![
        node(
            "tall",
            Some("back"),
            "frame",
            [-85.0, 145.0, 260.0, 10.0],
            json!({"fill":"#ffcc00","radius":[2, 5, 3, 4],"rotate":90,"shadow":shadow}),
        ),
        node(
            "steps",
            Some("back"),
            "frame",
            [84.0, 12.0, 20.0, 14.0],
            json!({"fill":"#38c5b0","radius":[6, 2, 6, 2],"rotate":4,"shadow":shadow,
                "repeat":{"type":"linear","count":7,"offset":[1, 41]}}),
        ),
        node(
            "soft",
            Some("back"),
            "rectangle",
            [-20.0, 130.0, 90.0, 30.0],
            json!({"fill":"#d02080","flip":"x","rotate":70,"effects":[{"type":"blur","radius":3}]}),
        ),
        node(
            "glass",
            Some("back"),
            "frame",
            [-60.0, 150.0, 240.0, 30.0],
            json!({"fill":"#ffffff50","rotate":80,"effects":[{"type":"backdrop-blur","radius":5}]}),
        ),
    ];
    // Every filter is whole in the bands that it reaches.
    assert_eq!(same_in_bands(more), 0);
}
