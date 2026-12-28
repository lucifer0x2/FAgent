//! A vector from layout to its files, through a state and the cut of its subtree. The layout input
//! is written here; `tests/vector_authoring.rs` starts from a batch.
use super::{super::states, render, ExportSetting, ExportSpec, Rendered, StoredFile};
use super::{AssetSource, Painter};
use fagent_layout::{compute, LayoutInput, LayoutStep, MeasureCache};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// The scene of a layout input without text, in its state, as a job has it.
fn scene(input: &Value) -> Value {
    let layout: LayoutInput = serde_json::from_value(input.clone()).unwrap();
    let Ok(LayoutStep::Ready { scene }) = compute(&layout, &MeasureCache::new()) else {
        panic!("no text, so it is ready");
    };
    let mut scene = serde_json::to_value(scene).unwrap();
    states::apply(&mut scene, input);
    scene
}

/// A frame of 200×100 with a check of 48×48 in it, in state `state`.
fn computed(state: &str) -> Value {
    let input = json!({"schemaVersion":1,"projectId":"p","revision":1,"frameId":"frame",
        "viewport":{"width":200,"height":100},"theme":"default","state":state,"nodes":[
            {"id":"frame","parentId":null,"kind":"frame","props":{"fill":"#ffffff"}},
            {"id":"check","parentId":"frame","kind":"vector","props":{"x":20,"y":30,"width":48,
                "path":"M20 6 9 17l-5-5","stroke":{"color":"#ff0000","width":2},
                "states":{"hover":{"stroke":{"color":"#0000ff"}}}}}],"fonts":[],"assets":[]});
    json!({"scene":scene(&input),"readiness":[]})
}

async fn files(node: &str, state: &str) -> Vec<StoredFile> {
    export(node, &computed(state), &[("png", 1.0), ("svg", 1.0)]).await
}

async fn export(node: &str, computed: &Value, formats: &[(&str, f64)]) -> Vec<StoredFile> {
    let root = tempfile::tempdir().unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let assets = AssetSource {
        store: fagent_storage::Store::open(root.path()).unwrap().into(),
        project_id: "p".into(),
        cached: Some(Default::default()),
        deadline: Some(deadline),
    };
    let mut painter = Painter::Native {
        bytes: Default::default(),
        deadline,
        readiness: Vec::new(),
    };
    let settings = formats.iter().map(|(format, scale)| ExportSetting {
        format: (*format).into(),
        scale: (*format == "png").then_some(*scale),
        width: None,
        height: None,
        file_name: format!("{node}.{format}"),
        svg_id_attribute: false,
    });
    let spec = ExportSpec {
        node_id: node.into(),
        settings: settings.collect(),
    };
    let rendered = render(&mut painter, &assets, computed, &spec).await;
    match rendered.unwrap() {
        Rendered::Export(files) => files,
        Rendered::Frame(_) => panic!("not an export"),
    }
}

fn pixel(file: &StoredFile, x: usize, y: usize) -> [u8; 4] {
    let mut reader = png::Decoder::new(std::io::Cursor::new(&file.bytes))
        .read_info()
        .unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let width = reader.next_frame(&mut data).unwrap().width as usize;
    let at = (y * width + x) * 4;
    data[at..at + 4].try_into().unwrap()
}

#[tokio::test]
async fn an_icon_and_its_frame_export_as_png_and_svg() {
    for (state, color, hex) in [
        ("default", [255, 0, 0, 255], "#ff0000"),
        ("hover", [0, 0, 255, 255], "#0000ff"),
    ] {
        let alone = files("check", state).await;
        // The corner of the check, at 9,17 of 24, on nothing.
        assert_eq!(pixel(&alone[0], 18, 33), color, "{state}");
        assert_eq!(pixel(&alone[0], 40, 40), [0; 4]);
        let svg = std::str::from_utf8(&alone[1].bytes).unwrap();
        let start = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"48\" height=\"48\" viewBox=\"0 0 24 24\"><path d=\"M20 6 9 17l-5-5\"";
        assert!(svg.starts_with(start), "{svg}");
        assert!(
            svg.contains(hex) && svg.contains("stroke-width=\"2\""),
            "{svg}"
        );
        // The stroke is drawn, so nothing is missing from either file.
        for file in &alone {
            assert!(file.meta.get("diagnostics").is_none(), "{}", file.meta);
        }
        let frame = files("frame", state).await;
        assert_eq!(pixel(&frame[0], 20 + 18, 30 + 33), color);
        assert_eq!(pixel(&frame[0], 20 + 40, 30 + 40), [255; 4]);
        let svg = std::str::from_utf8(&frame[1].bytes).unwrap();
        assert!(
            svg.contains("<g transform=\"matrix(2 0 0 2 20 30)\"><path"),
            "{svg}"
        );
    }
}

/// Turns each layout input `<name>.input.json` in the folder `VECTOR_SCENES` into what a server
/// makes of it in every state: `<name>.<state>.json`, a scene with the note of a Chromium server
/// about its PNG, and the exported `.svg`, `@1.png` and `@2.png` of the frame. For
/// `web/tests/vector-scenes.mjs`.
#[tokio::test]
#[ignore = "only for web/tests/vector-scenes.mjs"]
async fn writes_the_scenes_of_the_preview_run() {
    let folder = std::env::var_os("VECTOR_SCENES").expect("VECTOR_SCENES=<folder>");
    let folder = std::path::Path::new(&folder);
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        let Some(name) = name.strip_suffix(".input.json") else {
            continue;
        };
        let mut input: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for state in ["default", "hover", "focus", "pressed"] {
            input["state"] = json!(state);
            let mut computed = json!({"scene":scene(&input),"readiness":[]});
            let formats = [("svg", 1.0), ("png", 1.0), ("png", 2.0)];
            let root = input["frameId"].as_str().unwrap();
            let files = export(root, &computed, &formats).await;
            for (file, end) in files.iter().zip([".svg", "@1.png", "@2.png"]) {
                std::fs::write(folder.join(format!("{name}.{state}{end}")), &file.bytes).unwrap();
            }
            crate::vector_diagnostics::append(&mut computed["scene"], None);
            let scene = computed["scene"].to_string();
            std::fs::write(folder.join(format!("{name}.{state}.json")), scene).unwrap();
        }
    }
}
