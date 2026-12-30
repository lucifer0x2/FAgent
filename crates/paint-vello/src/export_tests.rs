//! The `vello_cpu` export keeps the shared `fagent-paint-core` strict contract (codes,
//! readiness, diagnostics, draw counters, sizes; checked equal to the former tiny-skia painter
//! until it was removed) and its PNG bytes are deterministic.
use crate::export;
use fagent_paint_core::{encode_png, PaintScene, RenderOptions, ResourceBytes, Resources};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::cell::Cell;

const FONT: &[u8] = include_bytes!("../../../renderer/fonts/NotoSans.ttf");

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn png_bytes() -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 3, 2);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let data = [255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255].repeat(2);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&data)
        .unwrap();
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

/// Text (with a glyph Noto lacks), image, gradient, shadow, stroke, clip and group opacity.
fn scene() -> Value {
    let text = node(
        "text",
        Some("card"),
        "text",
        [6.0, 4.0, 70.0, 30.0],
        json!({
        "fontId":"noto","fill":"#183860","fontSize":15,"lineHeight":20,
        "lines":[{"text":"Café ⌘ fj","x":0,"y":16,"width":66}],
        "decoration":{"line":"underline","offset":2,"thickness":1}}),
    );
    json!({"schemaVersion":1,"coordinateSpace":"frame-local",
        "provenance":{"projectId":"p","revision":1,"frameId":"f","viewport":{"width":96,"height":72},
            "theme":"default","state":"default","sceneVersion":"scene-3","rendererVersion":"web-4",
            "sourceSceneKey":"key","fontManifestHash":"fonts","assetManifestHash":"assets"},
        "nodes":[
            node("card", None, "frame", [4.0, 4.0, 86.0, 62.0], json!({"clip":true,"opacity":0.8,
                "fill":{"type":"linear","angle":30,"stops":[[0,"#ffeeddff"],[1,"#2255dd88"]]},
                "shadow":[{"x":2,"y":3,"blur":6,"spread":1,"color":"#15273899","inset":false}],
                "stroke":{"align":"inside","width":[2,2,2,2],"color":["#223344","#223344","#223344","#223344"]}})),
            text,
            node("image", Some("card"), "image", [40.0, 30.0, 40.0, 28.0], json!({"assetId":"img","fill":"transparent"})),
        ],
        "fonts":[{"id":"noto","family":"Noto","weight":400,"style":"normal","hash":sha(FONT),"url":"unused"}],
        "assets":[{"id":"img","mediaType":"image/png","hash":sha(&png_bytes()),"url":"unused"}],
        "diagnostics":[]})
}

fn parse(v: Value) -> PaintScene {
    serde_json::from_value(v).unwrap()
}

/// The observable export result: Ok(size, counters, readiness, diagnostics) or Err(code, readiness).
fn outcome(r: Result<fagent_paint_core::Raster, fagent_paint_core::RenderError>) -> Value {
    match r {
        Ok(r) => json!({"size":[r.width,r.height],"lines":r.draw.drawn_lines,
            "readiness":r.readiness,"diagnostics":r.diagnostics,"key":r.source_scene_key}),
        Err(e) => json!({"code":e.code,"readiness":e.readiness}),
    }
}

fn export_outcome(
    scene: &PaintScene,
    fonts: Option<&[u8]>,
    image: Option<&[u8]>,
    scale: f64,
) -> Value {
    let font_hash = fonts.map(sha).unwrap_or_default();
    let image_hash = image.map(sha).unwrap_or_default();
    let mut r = Resources::default();
    if let Some(bytes) = fonts {
        r.fonts.insert(
            "noto".into(),
            ResourceBytes {
                hash: &font_hash,
                bytes,
            },
        );
    }
    if let Some(bytes) = image {
        r.assets.insert(
            "img".into(),
            ResourceBytes {
                hash: &image_hash,
                bytes,
            },
        );
    }
    let o = RenderOptions {
        scale,
        ..Default::default()
    };
    outcome(export::render(scene, &r, &o))
}

/// Expected code, scene, font bytes, image bytes, scale.
type Case<'a> = (&'a str, PaintScene, Option<&'a [u8]>, Option<&'a [u8]>, f64);

#[test]
fn strict_contract_codes_readiness_and_diagnostics() {
    let png = png_bytes();
    let ok = parse(scene());
    let vello = export_outcome(&ok, Some(FONT), Some(&png), 2.0);
    assert_eq!(vello["size"], json!([192, 144]));
    assert_eq!(vello["lines"], 1);
    assert_eq!(vello["key"], "key");
    assert_eq!(
        vello["readiness"],
        json!([{"id":"img","kind":"asset","status":"ready"},
            {"id":"noto","kind":"font","status":"ready"}])
    );
    let diagnostics = vello["diagnostics"].to_string();
    assert!(diagnostics.contains("MISSING_GLYPH"), "{diagnostics}");

    let mut cases: Vec<Case> = vec![
        ("RESOURCE_NOT_READY", ok.clone(), None, Some(&png), 1.0),
        ("PIXEL_BUDGET", ok.clone(), Some(FONT), Some(&png), 0.0),
        ("PIXEL_BUDGET", ok.clone(), Some(FONT), Some(&png), 4.5),
    ];
    let mut corrupt = scene();
    corrupt["assets"][0]["hash"] = json!(sha(b"not an image"));
    cases.push((
        "RESOURCE_NOT_READY",
        parse(corrupt),
        Some(FONT),
        Some(b"not an image"),
        1.0,
    ));
    let mut version = scene();
    version["provenance"]["rendererVersion"] = json!("web-3");
    cases.push((
        "PIPELINE_MISMATCH",
        parse(version),
        Some(FONT),
        Some(&png),
        1.0,
    ));
    let mut hash = scene();
    hash["fonts"][0]["hash"] = json!("0".repeat(64));
    cases.push((
        "PIPELINE_MISMATCH",
        parse(hash),
        Some(FONT),
        Some(&png),
        1.0,
    ));
    let mut duplicate = scene();
    duplicate["nodes"][2]["id"] = json!("text");
    cases.push((
        "SCENE_INVALID",
        parse(duplicate),
        Some(FONT),
        Some(&png),
        1.0,
    ));
    let mut cycle = scene();
    cycle["nodes"][0]["parentId"] = json!("text");
    cases.push(("SCENE_INVALID", parse(cycle), Some(FONT), Some(&png), 1.0));
    let mut color = scene();
    color["nodes"][0]["shadow"][0]["color"] = json!("red");
    cases.push(("SCENE_INVALID", parse(color), Some(FONT), Some(&png), 1.0));
    // A dash needs two positive lengths and one width and color on every side.
    for (key, value, dash) in [
        ("width", json!([2, 2, 4, 2]), json!([4, 2])),
        (
            "color",
            json!(["#223344", "#223344", "#223344", "#ffffff"]),
            json!([4, 2]),
        ),
        ("width", json!([2, 2, 2, 2]), json!([0, 2])),
    ] {
        let mut dashed = scene();
        dashed["nodes"][0]["stroke"][key] = value;
        dashed["nodes"][0]["stroke"]["dash"] = dash;
        cases.push(("SCENE_INVALID", parse(dashed), Some(FONT), Some(&png), 1.0));
    }
    // Extra strokes need `stroke`, number at most 3 and pass the same stroke check.
    let extra = json!({"color":["#ff0000","#ff0000","#ff0000","#ff0000"],"width":[2,2,2,2],
        "align":"outside"});
    let mut bad = extra.clone();
    bad["align"] = json!("middle");
    for (stroke, extras) in [
        (Value::Null, json!([extra])),
        (json!(1), json!([extra, extra, extra, extra])),
        (json!(1), json!([extra, bad])),
    ] {
        let mut s = scene();
        if stroke.is_null() {
            s["nodes"][0].as_object_mut().unwrap().remove("stroke");
        }
        s["nodes"][0]["extraStrokes"] = extras;
        cases.push(("SCENE_INVALID", parse(s), Some(FONT), Some(&png), 1.0));
    }
    // A box takes 7 more fills, each a paint within its limits; text takes none.
    let falling = json!({"type":"linear","angle":0,"stops":[[1,"#fff"],[0,"#000"]]});
    let text = scene()["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .position(|n| n["kind"] == "text");
    for (node, extras) in [
        (0, json!(vec!["#0003"; 8])),
        (0, json!(["#0003", falling])),
        (text.unwrap(), json!(["#0003"])),
    ] {
        let mut s = scene();
        s["nodes"][node]["extraFills"] = extras;
        cases.push(("SCENE_INVALID", parse(s), Some(FONT), Some(&png), 1.0));
    }
    // What only a text has, within its limits; a stroke's paint is one like a fill.
    let line = |paint: Value| json!({"paint":paint,"width":2,"align":"outside"});
    let shadow = |spread: f32| json!({"x":0,"y":2,"blur":4,"spread":spread,"color":"#000"});
    let dashed = |more: Value| {
        let mut stroke =
            json!({"color":["#000","#000","#000","#000"],"width":[1,1,1,1],"align":"inside"});
        stroke
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        stroke
    };
    for (node, field, value) in [
        (text.unwrap(), "textStroke", line(falling.clone())),
        (
            text.unwrap(),
            "textStroke",
            json!({"paint":"#000","width":-1,"align":"outside"}),
        ),
        (
            text.unwrap(),
            "textStroke",
            json!({"paint":"#000","width":1,"align":"left"}),
        ),
        (text.unwrap(), "textShadow", json!([shadow(1.0)])),
        (text.unwrap(), "textShadow", json!(vec![shadow(0.0); 5])),
        (0, "textStroke", line(json!("#000"))),
        (0, "textShadow", json!([shadow(0.0)])),
        (
            0,
            "stroke",
            json!({"color":["#000","#000","#000","#000"],"width":[1,1,1,1],
            "align":"inside","paint":falling}),
        ),
        // A pattern begins with its `dash`, and goes with one.
        (
            0,
            "stroke",
            dashed(json!({"dash":[4,2],"dashes":[4,3,1,2]})),
        ),
        (
            0,
            "stroke",
            dashed(json!({"dash":[4,2],"dashes":[4,2,0,2]})),
        ),
        (0, "stroke", dashed(json!({"dashes":[4,2,1,2]}))),
        (0, "stroke", dashed(json!({"cap":"round"}))),
        (0, "stroke", dashed(json!({"dash":[4,2],"dashOffset":1e6}))),
    ] {
        let mut s = scene();
        s["nodes"][node][field] = value;
        cases.push(("SCENE_INVALID", parse(s), Some(FONT), Some(&png), 1.0));
    }
    for (code, s, font, image, scale) in cases {
        let vello = export_outcome(&s, font, image, scale);
        assert_eq!(vello["code"], code, "{vello}");
        assert!(vello["readiness"].is_array(), "{vello}");
    }
}

#[test]
fn cancellation_is_cooperative_and_reported() {
    let png = png_bytes();
    let (font_hash, image_hash) = (sha(FONT), sha(&png));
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
    let s = parse(scene());
    // Cancel at every check in turn: never a raster, always CANCELLED.
    for after in 0..40 {
        let calls = Cell::new(0);
        let cancelled = || {
            calls.set(calls.get() + 1);
            calls.get() > after
        };
        let o = RenderOptions {
            cancelled: Some(&cancelled),
            ..Default::default()
        };
        match export::render(&s, &r, &o) {
            Err(e) => assert_eq!(e.code, "CANCELLED"),
            Ok(_) => return assert!(after > 3, "finished after {after} checks"),
        }
    }
    panic!("export never completed");
}

#[test]
fn png_bytes_are_deterministic_across_runs() {
    let png = png_bytes();
    let (font_hash, image_hash) = (sha(FONT), sha(&png));
    let render = || {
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
        let o = RenderOptions {
            scale: 2.4,
            ..Default::default()
        };
        encode_png(&export::render(&parse(scene()), &r, &o).unwrap()).unwrap()
    };
    let first = render();
    for _ in 0..3 {
        assert_eq!(sha(&render()), sha(&first));
    }
}

#[test]
fn dashed_stroke_png_is_deterministic_and_differs_from_the_solid_one() {
    let png = png_bytes();
    let (font_hash, image_hash) = (sha(FONT), sha(&png));
    let render = |dash: Option<Value>| {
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
        let mut s = scene();
        if let Some(d) = dash {
            s["nodes"][0]["stroke"]["dash"] = d;
        }
        let o = RenderOptions {
            scale: 2.0,
            ..Default::default()
        };
        sha(&encode_png(&export::render(&parse(s), &r, &o).unwrap()).unwrap())
    };
    let dashed = render(Some(json!([6, 3])));
    assert_eq!(render(Some(json!([6, 3]))), dashed);
    assert_ne!(render(None), dashed);
    // `dash: []` passes scene validation and paints the solid stroke.
    assert_eq!(render(Some(json!([]))), render(None));
}

#[test]
fn extra_strokes_png_is_deterministic_and_differs_from_one_stroke() {
    let png = png_bytes();
    let (font_hash, image_hash) = (sha(FONT), sha(&png));
    let render = |extra: bool| {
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
        let mut s = scene();
        if extra {
            s["nodes"][0]["extraStrokes"] = json!([{"color":["#ff0000","#ff0000","#ff0000",
                "#ff0000"],"width":[2,2,2,2],"align":"outside","dash":[4,2]}]);
        }
        let o = RenderOptions {
            scale: 2.0,
            ..Default::default()
        };
        sha(&encode_png(&export::render(&parse(s), &r, &o).unwrap()).unwrap())
    };
    let two = render(true);
    assert_eq!(render(true), two);
    assert_ne!(render(false), two);
}

/// FB-18: hidden/// FB-18: hidden (`visible:false`) text and images are never painted, so a strict export
/// needs neither their font nor their image, even when both are absent from the manifest.
#[test]
fn hidden_nodes_need_no_font_or_image() {
    let png = png_bytes();
    let mut s = scene();
    let nodes = s["nodes"].as_array_mut().unwrap();
    nodes.push(node(
        "ghost-text",
        Some("card"),
        "text",
        [4.0, 4.0, 0.0, 0.0],
        json!({"fontId":"gone","hidden":true}),
    ));
    nodes.push(node(
        "ghost-image",
        Some("card"),
        "image",
        [4.0, 4.0, 0.0, 0.0],
        json!({"assetId":"gone","hidden":true}),
    ));
    let hidden = parse(s.clone());
    let base = export_outcome(&parse(scene()), Some(FONT), Some(&png), 1.0);
    let with_hidden = export_outcome(&hidden, Some(FONT), Some(&png), 1.0);
    assert!(with_hidden.get("code").is_none(), "{with_hidden}");
    assert_eq!(with_hidden["readiness"], base["readiness"]);
    assert_eq!(with_hidden["lines"], base["lines"]);
    // Shown, the same nodes fail the strict export.
    for index in [3, 4] {
        let mut shown = s.clone();
        shown["nodes"][index]
            .as_object_mut()
            .unwrap()
            .remove("hidden");
        let outcome = export_outcome(&parse(shown), Some(FONT), Some(&png), 1.0);
        assert_eq!(outcome["code"], "RESOURCE_NOT_READY", "{outcome}");
    }
}

/// So is one that only a stroke or the outline of a text refers to.
#[test]
fn the_image_of_a_stroke_has_to_be_there() {
    let png = png_bytes();
    let image = json!({"type":"image","assetId":"img","fit":"cover"});
    let ring = json!({"color":["#888","#888","#888","#888"],"width":[2,2,2,2],"align":"inside",
        "paint":image});
    for (kind, field, stroke) in [
        ("frame", "stroke", ring),
        (
            "text",
            "textStroke",
            json!({"paint":image,"width":2,"align":"center"}),
        ),
    ] {
        let mut s = scene();
        let nodes = s["nodes"].as_array_mut().unwrap();
        nodes.retain(|n| n["kind"] != "image");
        let node = nodes.iter_mut().find(|n| n["kind"] == kind).unwrap();
        node[field] = stroke;
        let there = export_outcome(&parse(s.clone()), Some(FONT), Some(&png), 1.0);
        assert!(there.get("code").is_none(), "{there}");
        let gone = export_outcome(&parse(s), Some(FONT), None, 1.0);
        assert_eq!(gone["code"], "RESOURCE_NOT_READY", "{gone}");
    }
}

/// An image that only a fill refers to is needed like one of an image node.
#[test]
fn the_image_of_a_fill_has_to_be_there() {
    let png = png_bytes();
    let mut s = scene();
    s["nodes"].as_array_mut().unwrap().remove(2);
    s["nodes"][0]["fill"] = json!("transparent");
    s["nodes"][0]["extraFills"] = json!([{"type":"image","assetId":"img","fit":"tile"}]);
    let there = export_outcome(&parse(s.clone()), Some(FONT), Some(&png), 1.0);
    assert_eq!(there["readiness"][0]["status"], "ready", "{there}");
    let gone = export_outcome(&parse(s.clone()), Some(FONT), None, 1.0);
    assert_eq!(gone["code"], "RESOURCE_NOT_READY", "{gone}");

    // Not in the manifest at all, which says nothing about it.
    s["nodes"][0]["extraFills"][0]["assetId"] = json!("other");
    let unknown = export_outcome(&parse(s.clone()), Some(FONT), Some(&png), 1.0);
    assert_eq!(unknown["code"], "RESOURCE_NOT_READY", "{unknown}");
    s["nodes"][0]["hidden"] = json!(true);
    s["nodes"][1]["hidden"] = json!(true);
    let hidden = export_outcome(&parse(s), Some(FONT), Some(&png), 1.0);
    assert!(hidden.get("code").is_none(), "{hidden}");
}

/// An image drawn pixel for pixel is what [`crate::adjust`] makes of the decoded one, to the bit: boards
/// and covers draw that as well. The asset itself and another look of it are beside it.
#[test]
fn adjusted_pixels_are_the_same_in_an_export() {
    let looks = [
        json!({}),
        json!({"exposure":0.25,"temperature":-0.5,"shadows":0.75}),
        json!({"saturation":-1}),
    ];
    let mut v = scene();
    let place = |i: usize| [3.0 * i as f32, 0.0, 3.0, 2.0];
    let mut nodes = vec![node(
        "root",
        None,
        "frame",
        [0.0, 0.0, 96.0, 72.0],
        json!({"fill":"transparent","radius":0}),
    )];
    for (i, look) in looks.iter().enumerate() {
        let mut image = json!({"assetId":"img","fit":"fit","fill":"transparent","radius":0});
        if i > 0 {
            image["adjust"] = look.clone();
        }
        nodes.push(node(
            &format!("n{i}"),
            Some("root"),
            "image",
            place(i),
            image,
        ));
        // As the fill of a box it is the same.
        let paint = json!({"type":"image","assetId":"img","fit":"fit","adjust":look});
        let [x, _, w, h] = place(i);
        let fill = json!({"fill":"transparent","extraFills":[paint],"radius":0});
        nodes.push(node(
            &format!("b{i}"),
            Some("root"),
            "rectangle",
            [x, 10.0, w, h],
            fill,
        ));
    }
    v["nodes"] = json!(nodes);
    let (png, font_hash) = (png_bytes(), sha(FONT));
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
    let options = RenderOptions::default();
    let raster = export::render(&parse(v), &r, &options).unwrap();
    let decoded = fagent_paint_core::decode_image(&png, "image/png", &options).unwrap();
    let mut seen = Vec::new();
    for (i, look) in looks.iter().enumerate() {
        let adjust = serde_json::from_value(look.clone()).unwrap();
        let mut expected = decoded.rgba.clone();
        crate::adjust(
            &fagent_layout::image_key("img", Some(&adjust)),
            &mut expected,
        );
        for top in [0, 10] {
            for row in 0..2 {
                let at = ((top + row) * 96 + 3 * i) * 4;
                let drawn = &raster.rgba[at..at + 12];
                assert_eq!(
                    drawn,
                    &expected[row * 12..row * 12 + 12],
                    "{look} at {top}, {row}"
                );
            }
        }
        seen.push(expected);
    }
    assert!(seen[0] != seen[1] && seen[1] != seen[2] && seen[0] == decoded.rgba);
}

/// However many effects of pixels a design has, a preview gets files of a size that can be kept: the largest have
/// fewer pixels, and cover what they did.
#[test]
fn files_for_a_preview_are_within_their_bytes() {
    let grain =
        json!({"type":"noise","size":1,"density":1,"colors":["#ff0000","#00ff88","#2244ff"]});
    let mut nodes = vec![node(
        "frame",
        None,
        "frame",
        [0.0, 0.0, 400.0, 400.0],
        json!({}),
    )];
    let effect = json!([{"type":"halftone","size":4}]);
    for (id, x, y, side) in [
        ("a", 0.0, 0.0, 180.0),
        ("b", 200.0, 0.0, 180.0),
        ("c", 0.0, 200.0, 20.0),
    ] {
        let look = json!({"extraFills":[grain],"effects":effect,"radius":0});
        nodes.push(node(
            id,
            Some("frame"),
            "rectangle",
            [x, y, side, side],
            look,
        ));
    }
    let mut v = scene();
    v["nodes"] = json!(nodes);
    (v["fonts"], v["assets"]) = (json!([]), json!([]));
    v["provenance"]["viewport"] = json!({"width":400,"height":400});
    let scene = parse(v);
    let resources = Resources::default();
    let files = |most: usize| {
        let options = RenderOptions::default();
        export::pictures(&scene, &resources, &options, most).unwrap()
    };
    let bytes = |found: &export::Pictures| -> usize {
        let paints = found.paints.iter().map(|(_, file)| file.png.len());
        let nodes = found.nodes.iter().map(|(_, file)| file.png.len());
        paints.chain(nodes).sum()
    };
    let whole = files(usize::MAX);
    assert_eq!((whole.paints.len(), whole.nodes.len()), (1, 3));
    for part in [2, 5, 20] {
        let most = bytes(&whole) / part;
        let less = files(most);
        let now = bytes(&less);
        assert!(
            now <= most && now > most / 3,
            "1 of {part}: {now} of {most}"
        );
        for ((id, file), (_, own)) in less.nodes.iter().zip(&whole.nodes) {
            assert_eq!(file.area, own.area, "{id}");
        }
        assert!(less.nodes[0].1.png.len() < whole.nodes[0].1.png.len());
        assert_eq!(
            less.nodes[2].1.png, whole.nodes[2].1.png,
            "a small one stays"
        );
    }
}
