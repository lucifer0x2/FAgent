use fagent_scene_wasm::SceneEngine;
use serde_json::{json, Value};

const FONT: &[u8] = include_bytes!("../../../renderer/fonts/NotoSans.ttf");
const HASH: &str = "bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d";

fn snapshot() -> Value {
    json!({
        "schemaVersion":4,"projectId":"advisories","slug":"test","name":"Test","revision":7,
        "nodes":[
            {"id":"page","parentId":null,"sortKey":0,"kind":"page","props":{}},
            {"id":"frame","parentId":"page","sortKey":0,"kind":"frame",
                "props":{"width":200,"height":100,"clip":true}},
            {"id":"text","parentId":"frame","sortKey":0,"kind":"text",
                "props":{"text":"PRIVATE_COPY","fontId":"font","fontSize":16,"lineHeight":24,
                    "width":120,"height":1,"x":180,"y":10}}
        ],
        "tokens":[],"styles":[],"assets":[],
        "fonts":[{"id":"font","family":"Noto Sans","weight":400,"style":"normal",
            "assetId":null,"bundledId":"noto","contentHash":HASH,"license":"OFL","status":"ready"}],
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"}
    })
}

fn compute(snapshot: &Value) -> Value {
    let mut engine = SceneEngine::new();
    engine.load_font("font", HASH, FONT).unwrap();
    serde_json::from_str(
        &engine
            .compute_json(&snapshot.to_string(), "frame", 200., 100., "default")
            .unwrap(),
    )
    .unwrap()
}

fn overflow(scene: &Value) -> Vec<&Value> {
    scene["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["code"] == "TEXT_CONTENT_OUTSIDE_BOX")
        .collect()
}

#[test]
fn json_advisories_keep_measured_evidence_and_the_emitted_scene_provenance() {
    let scene = compute(&snapshot());
    let items = overflow(&scene);
    assert_eq!(items.len(), 1);
    let item = items[0];
    assert_eq!(item["nodeId"], "text");
    assert_eq!(item["severity"], "warning");
    assert_eq!(item["intentionalOverflow"], false);
    assert_eq!(item["inkEvidence"], "measured");
    assert_eq!(item["examples"][0]["clipNodeIds"], json!(["frame"]));
    assert_eq!(
        item["sourceSceneKey"],
        scene["provenance"]["sourceSceneKey"]
    );
    let summary = scene["diagnostics"].as_array().unwrap().last().unwrap();
    assert_eq!(summary["code"], "TEXT_OVERFLOW_SUMMARY");
    assert_eq!(summary["reportedNodes"], 1);
    assert_eq!(summary["omittedNodes"], 0);
    assert_eq!(summary["provenance"], scene["provenance"]);
    assert_ne!(scene["provenance"]["engine"], "native");
    assert!(!scene["diagnostics"].to_string().contains("PRIVATE_COPY"));
}

#[test]
fn note_intent_on_text_and_ancestors_changes_only_advisory_severity() {
    let base = snapshot();
    let original = compute(&base);
    for id in ["text", "frame"] {
        let mut snapshot = base.clone();
        snapshot["notes"] = json!([{
            "id":"note","nodeId":id,"text":"Intentional Overflow: PRIVATE_NOTE"
        }]);
        let scene = compute(&snapshot);
        let item = overflow(&scene)[0];
        assert_eq!(item["severity"], "info");
        assert_eq!(item["intentionalOverflow"], true);
        assert_eq!(scene["nodes"], original["nodes"]);
        assert!(!scene["diagnostics"].to_string().contains("PRIVATE_NOTE"));
    }
}

#[test]
fn master_and_instance_notes_apply_to_resolved_placed_text() {
    let mut base = snapshot();
    base["nodes"][1]["id"] = json!("master");
    base["nodes"][1]["props"]["component"] = json!({"name":"Overflow"});
    base["nodes"][2]["parentId"] = json!("master");
    base["nodes"].as_array_mut().unwrap().extend([
        json!({"id":"frame","parentId":"page","sortKey":1,"kind":"frame",
            "props":{"width":200,"height":100}}),
        json!({"id":"placed","parentId":"frame","sortKey":0,"kind":"instance",
            "props":{"componentId":"master"}}),
    ]);
    let original = compute(&base);
    assert_eq!(overflow(&original)[0]["nodeId"], "placed/text");
    for id in ["master", "text", "placed"] {
        let mut snapshot = base.clone();
        snapshot["notes"] = json!([{
            "id":"note","nodeId":id,"text":"intentional overflow: placed design"
        }]);
        let scene = compute(&snapshot);
        assert_eq!(overflow(&scene)[0]["intentionalOverflow"], true, "{id}");
        assert_eq!(scene["nodes"], original["nodes"]);
    }
}

#[test]
fn max_lines_with_ellipsis_keeps_a_one_line_box_free_of_overflow() {
    let mut base = snapshot();
    base["nodes"][2]["props"] = json!({"text":"A long sentence that wraps past one line",
        "fontId":"font","fontSize":16,"lineHeight":24,"width":120,"height":24,"x":10,"y":10});
    let scene = compute(&base);
    assert_eq!(
        overflow(&scene).len(),
        1,
        "wrapping text overflows one line"
    );
    let mut clamped = base.clone();
    clamped["nodes"][2]["props"]["maxLines"] = json!(1);
    clamped["nodes"][2]["props"]["textOverflow"] = json!("ellipsis");
    let scene = compute(&clamped);
    assert!(overflow(&scene).is_empty(), "{}", scene["diagnostics"]);
    let text = scene["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "text")
        .unwrap();
    let lines = text["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 1);
    assert!(lines[0]["text"].as_str().unwrap().ends_with('\u{2026}'));
    assert!(lines[0]["width"].as_f64().unwrap() <= 120.0);
}

/// FB-36: a 900-high overlay with an authored clip:true over a taller column cuts a label
/// that fits its own box; that is info, not a warning. An instance keeps its master's flag.
#[test]
fn an_authored_overlay_clip_is_info_and_instances_keep_the_flag() {
    let mut snapshot = snapshot();
    snapshot["nodes"] = json!([
        {"id":"page","parentId":null,"sortKey":0,"kind":"page","props":{}},
        {"id":"column","parentId":"page","sortKey":0,"kind":"frame",
            "props":{"width":400,"height":1400}},
        {"id":"overlay","parentId":"column","sortKey":0,"kind":"frame",
            "props":{"width":400,"height":900,"x":0,"y":0,"clip":true}},
        {"id":"text","parentId":"overlay","sortKey":0,"kind":"text",
            "props":{"text":"Label","fontId":"font","fontSize":16,"lineHeight":24,
                "width":200,"height":24,"x":20,"y":1000}},
        {"id":"card","parentId":"page","sortKey":1,"kind":"frame",
            "props":{"component":{"name":"Card"},"width":100,"height":50,"clip":true}},
        {"id":"placed","parentId":"column","sortKey":1,"kind":"instance",
            "props":{"componentId":"card","x":0,"y":0}}
    ]);
    let mut engine = SceneEngine::new();
    engine.load_font("font", HASH, FONT).unwrap();
    let scene: Value = serde_json::from_str(
        &engine
            .compute_json(&snapshot.to_string(), "column", 400., 1400., "default")
            .unwrap(),
    )
    .unwrap();
    assert!(overflow(&scene).is_empty(), "{}", scene["diagnostics"]);
    let items: Vec<_> = scene["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["code"] == "TEXT_CLIPPED_BY_ANCESTOR")
        .collect();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["severity"], "info");
    assert_eq!(items[0]["examples"][0]["clipNodeIds"], json!(["overlay"]));
    let node = |id: &str| {
        scene["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(node("overlay")["clipAuthored"], true);
    assert_eq!(node("column")["clip"], true);
    assert!(node("column").get("clipAuthored").is_none());
    assert_eq!(node("placed")["clipAuthored"], true);
}

/// This module is built without what finds the ink in an underline's way. A text that asks for that
/// keeps the axis that its lines were measured with.
#[test]
fn what_an_underline_lacks_takes_no_axis_from_its_text() {
    let mut base = snapshot();
    base["nodes"][2]["props"] = json!({"text":"Agency type jig","fontId":"font","fontSize":24,
        "lineHeight":32,"width":"hug","height":"hug","fontVariations":{"wdth":62.5}});
    let plain = compute(&base);
    base["nodes"][2]["props"]["textDecoration"] = json!({"line":"underline","skipInk":true});
    let lined = compute(&base);
    let text = |scene: &Value| scene["nodes"][1].clone();
    assert_eq!(text(&lined)["bounds"], text(&plain)["bounds"]);
    assert_eq!(text(&lined)["fontVariations"], json!({"wdth":62.5}));
    let said = |scene: &Value, code: &str| {
        let all = scene["diagnostics"].as_array().unwrap().iter();
        let of =
            all.filter(|d| d["code"] == code || d.as_str().is_some_and(|d| d.starts_with(code)));
        Vec::from_iter(of.cloned())
    };
    let canvas = said(&lined, "CANVAS_NOT_DRAWN");
    assert_eq!(canvas[0]["property"], "fontVariations", "{canvas:?}");
    for unavailable in said(&lined, "TEXT_FEATURES_UNAVAILABLE") {
        let unavailable = unavailable.as_str().unwrap();
        assert!(unavailable.contains("skipInk"), "{unavailable}");
        assert!(!unavailable.contains("fontVariations"), "{unavailable}");
    }
}
