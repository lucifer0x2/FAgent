//! `--sheets` (Task 61): three frames of 1920×1080 with 1,980 nodes of 24 px each, one of vectors
//! (the 14 icons of `crates/vector/fixtures` in turn), one of as many glyphs, and one of rounded
//! boxes. Per sheet:
//!
//! - `info sheet_<name>_prepared`: `Prepared::from_nodes`, where outlines are made, and its heap;
//! - `metric draw_sheet_<name>_<zoom>` and `render_…`: `draw` at 100 % and 50 % on a 2x screen into
//!   `vello_cpu`, and its rasterization, each run after a small pan as in a zoom;
//! - `metric export_sheet_<name>`: draw, render and PNG of the frame at 2x, without shortcuts;
//!
//! then `info sheets_ratio`: how much longer vectors take to encode than glyphs (the limit is 1.5).
//! `--write DIR` also writes the scenes for `spikes/vello-gpu/icon-sheets.mjs`, which draws them
//! with the web engine.
use crate::board::{self, ms, DEVICE};
use crate::fixture::{sha256_hex, FONTS};
use crate::{hex, metric};
use fagent_engine_wasm::{Backdrop, Model, Placement, View};
use fagent_paint_vello::Prepared;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Instant;
use vello_cpu::RenderContext;

const SIZE: (f64, f64) = (1920.0, 1080.0);
const COLUMNS: usize = 60;
const NODES: usize = COLUMNS * 33;
const INK: &str = "#17324d";
const NAMES: [&str; 3] = ["vectors", "glyphs", "boxes"];

fn node(id: String, parent: Option<&str>, kind: &str, b: [f64; 4], look: Value) -> Value {
    let mut node = json!({"id": id, "parentId": parent, "kind": kind,
        "bounds": {"x": b[0], "y": b[1], "width": b[2], "height": b[3]}, "lines": [],
        "fontId": null, "fontSize": 24, "lineHeight": 24, "assetId": null, "fit": "contain",
        "opacity": 1, "clip": false, "radius": 0, "crop": null, "fill": "transparent"});
    let fields = node.as_object_mut().expect("an object");
    fields.extend(look.as_object().expect("an object").clone());
    node
}

/// The scene field of each icon.
fn icons() -> Vec<Value> {
    let icons = include_str!("../../../vector/fixtures/icons.json");
    let icons: Vec<Value> = serde_json::from_str(icons).expect("icons");
    let vector = |icon: &Value| {
        let mut own = json!({"viewBox": icon["viewBox"], "parts": [{"d": icon["d"]}]});
        if icon["parts"].is_array() {
            own["parts"] = icon["parts"].clone();
        }
        match icon["strokeWidth"].as_f64() {
            None => own["fill"] = json!(INK),
            Some(width) => own["stroke"] = json!({"color": INK, "width": width}),
        }
        json!({"vector": own})
    };
    icons.iter().map(vector).collect()
}

fn sheet(name: &str) -> Value {
    const GLYPHS: [&str; 14] = [
        "&", "@", "%", "8", "$", "#", "Q", "R", "g", "S", "B", "?", "a", "W",
    ];
    let icons = icons();
    let font = &FONTS[3];
    let frame = json!({"fill": "#ffffff", "clip": true});
    let bounds = [0.0, 0.0, SIZE.0, SIZE.1];
    let mut nodes = vec![node(name.into(), None, "frame", bounds, frame)];
    for i in 0..NODES {
        let at = |i: usize| 4.0 + 32.0 * i as f64;
        let bounds = [at(i % COLUMNS), at(i / COLUMNS), 24.0, 24.0];
        // Neighbours differ.
        let turn = i * 5 % icons.len();
        let (kind, look) = match name {
            "vectors" => ("vector", icons[turn].clone()),
            "glyphs" => (
                "text",
                json!({"fill": INK, "fontId": font.id,
                    "lines": [{"text": GLYPHS[turn], "x": 0, "y": 20, "width": 16}]}),
            ),
            _ => ("rectangle", json!({"fill": INK, "radius": 6})),
        };
        nodes.push(node(format!("n{i}"), Some(name), kind, bounds, look));
    }
    json!({"schemaVersion": 1, "coordinateSpace": "frame-local", "nodes": nodes,
        "fonts": [{"id": font.id, "family": "Noto Sans", "weight": 400, "style": "normal",
            "hash": sha256_hex(font.bytes), "url": "/font.ttf"}],
        "assets": [], "diagnostics": [],
        "provenance": {"projectId": "sheets", "revision": 1, "frameId": name,
            "viewport": {"width": SIZE.0, "height": SIZE.1}, "theme": "default",
            "state": "default", "sceneVersion": "scene-3", "rendererVersion": "web-4",
            "sourceSceneKey": "key", "fontManifestHash": "fonts", "assetManifestHash": "assets"}})
}

fn model(name: &str, scene: &Value) -> Model {
    let mut model = Model::new();
    let font = &FONTS[3];
    let hash = sha256_hex(font.bytes);
    model.load_font(font.id, &hash, font.bytes).expect("font");
    model.insert_scene(&scene.to_string()).expect("scene");
    assert!(model.commit(name), "commit {name}");
    let (width, height) = SIZE;
    model.set_layout(vec![Placement {
        id: name.into(),
        x: 0.0,
        y: 0.0,
        width,
        height,
    }]);
    model
}

fn write(folder: &Path, name: &str, scene: &Value) {
    std::fs::create_dir_all(folder).expect("folder");
    let file = |name: String| folder.join(name);
    std::fs::write(file(format!("{name}.scene.json")), scene.to_string()).expect("scene file");
    std::fs::write(file("font.ttf".into()), FONTS[3].bytes).expect("font file");
}

pub fn run(runs: usize, folder: Option<&Path>) {
    let mut models = NAMES.map(|name| {
        let scene = sheet(name);
        if let Some(folder) = folder {
            write(folder, name, &scene);
        }
        model(name, &scene)
    });
    for (model, name) in models.iter().zip(NAMES) {
        prepared(model, name, runs);
    }
    let [full, half] = ["100", "50"].map(|zoom| views(&mut models, zoom, runs));
    for (model, name) in models.iter_mut().zip(NAMES) {
        export(model, name, runs);
    }
    println!("info sheets_ratio vectors_to_glyphs_100={full:.2} vectors_to_glyphs_50={half:.2} limit=1.5");
}

fn prepared(model: &Model, name: &str, runs: usize) {
    let frame = model.placed().next().expect("a frame");
    let times: Vec<f64> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(Prepared::from_nodes(&frame.scene.nodes));
            ms(start)
        })
        .collect();
    metric(&format!("prepare_sheet_{name}"), &times);
    println!(
        "info sheet_{name}_prepared nodes={} heap_bytes={}",
        frame.scene.nodes.len(),
        frame.prepared.heap_bytes()
    );
}

/// Draws the sheets in turn, so that whatever else the machine does slows all of them. Returns how
/// many times as long as the glyphs the vectors take to encode.
fn views(models: &mut [Model; 3], zoom: &str, runs: usize) -> f64 {
    let scale = if zoom == "100" { 2.0 } else { 1.0 };
    let mut context = RenderContext::new(DEVICE.0, DEVICE.1);
    let mut resources = vello_cpu::Resources::new();
    let (mut encode, mut render) = ([const { Vec::new() }; 3], [const { Vec::new() }; 3]);
    let (width, height) = (f64::from(DEVICE.0), f64::from(DEVICE.1));
    for step in 0..=runs {
        for (index, model) in models.iter_mut().enumerate() {
            let view = board::centered(model, scale, width, height);
            let view = View {
                tx: view.tx + 0.37 * step as f64,
                ..view
            };
            let (stats, encoding) = board::encode(&mut context, model, &view);
            let (rendering, rgba) = board::render(&mut context, &mut resources);
            if step == 0 {
                let name = NAMES[index];
                println!(
                    "info sheet_{name}_{zoom} nodes={} layers={} first_draw_ms={encoding:.2}",
                    stats.nodes, stats.layers
                );
                let hash = hex(Sha256::new_with_prefix(&rgba));
                println!("sha256 sheet_{name}_{zoom} {hash}");
                continue;
            }
            encode[index].push(encoding);
            render[index].push(rendering);
        }
    }
    for (index, name) in NAMES.into_iter().enumerate() {
        metric(&format!("draw_sheet_{name}_{zoom}"), &encode[index]);
        metric(&format!("render_sheet_{name}_{zoom}"), &render[index]);
    }
    let [vectors, glyphs, _] = encode.map(|mut times| {
        times.sort_by(f64::total_cmp);
        times[times.len() / 2]
    });
    vectors / glyphs
}

fn export(model: &mut Model, name: &str, runs: usize) {
    let (width, height) = (2.0 * SIZE.0, 2.0 * SIZE.1);
    let view = View {
        scale: 2.0,
        width,
        height,
        greek_below_px: 0.0,
        analytic_shadows_below: 0.0,
        backdrop: Backdrop::None,
        ..View::default()
    };
    let times: Vec<f64> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            let mut context = RenderContext::new(width as u16, height as u16);
            board::encode(&mut context, model, &view);
            let (_, rgba) = board::render(&mut context, &mut vello_cpu::Resources::new());
            let mut file = Vec::new();
            let mut encoder = png::Encoder::new(&mut file, width as u32, height as u32);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("png header");
            writer.write_image_data(&rgba).expect("png data");
            writer.finish().expect("png finish");
            ms(start)
        })
        .collect();
    metric(&format!("export_sheet_{name}"), &times);
}
