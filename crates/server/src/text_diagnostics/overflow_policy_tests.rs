//! FB-36/FB-47 severity policy: authored ancestor clips and small glyph ink overhang are info;
//! default clips, the text's own clip, advance overflow and larger ink stay warnings.
use super::{append, overflow::of_picture, overflow_items, page_overflow, reported, REPORTED};
use serde_json::{json, Value};

/// A 1400-high column (default clip) holding a 900-high overlay and a fitting label in it.
fn overlay(authored: bool, label_y: f64) -> Value {
    json!({"diagnostics":[],"provenance":{"sourceSceneKey":"policy"},"nodes":[
        {"id":"column","parentId":null,"kind":"frame","clip":true,
         "bounds":{"x":0,"y":0,"width":400,"height":1400}},
        {"id":"overlay","parentId":"column","kind":"frame","clip":true,"clipAuthored":authored,
         "bounds":{"x":0,"y":0,"width":400,"height":900}},
        {"id":"label","parentId":"overlay","kind":"text","fontId":"font","fontSize":16,
         "bounds":{"x":20,"y":label_y,"width":200,"height":24},
         "lines":[{"x":0,"y":18,"width":120,"inkBounds":{"x":0,"y":-12,"width":120,"height":16}}]}]})
}

/// A 16 px-style "J" line, 60 wide, at the start of a 200-wide box inside an unclipped group.
fn glyph(font_size: f64, ink_x: f64) -> Value {
    json!({"diagnostics":[],"provenance":{"sourceSceneKey":"ink"},"nodes":[
        {"id":"group","parentId":null,"kind":"group","clip":false,
         "bounds":{"x":0,"y":0,"width":400,"height":100}},
        {"id":"label","parentId":"group","kind":"text","fontId":"font","fontSize":font_size,
         "bounds":{"x":20,"y":20,"width":200,"height":24},
         "lines":[{"x":0,"y":18,"width":60,"inkBounds":{"x":ink_x,"y":-12,"width":58,"height":16}}]}]})
}

fn items(mut scene: Value) -> Vec<Value> {
    append(&mut scene, &[]);
    let list = scene["diagnostics"].as_array().unwrap();
    list.iter()
        .filter(|d| d["code"] != "TEXT_OVERFLOW_SUMMARY")
        .cloned()
        .collect()
}

#[test]
fn an_authored_overlay_clip_over_a_taller_column_is_info() {
    let found = items(overlay(true, 1000.));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["code"], "TEXT_CLIPPED_BY_ANCESTOR");
    assert_eq!(found[0]["severity"], "info");
    assert_eq!(found[0]["examples"][0]["clipNodeIds"], json!(["overlay"]));
    assert_eq!(found[0]["examples"][0]["advance"]["outsideOwnBox"], false);
    assert!(found[0]["message"].as_str().unwrap().contains("clip:false"));
}

#[test]
fn default_clips_own_overflow_and_an_outer_default_cut_still_warn() {
    let default = items(overlay(false, 1000.));
    assert_eq!(default[0]["code"], "TEXT_CONTENT_OUTSIDE_BOX");
    assert_eq!(default[0]["severity"], "warning");
    // The text does not fit its own box: the authored clip does not excuse that.
    let mut wide = overlay(true, 1000.);
    wide["nodes"][2]["lines"][0]["width"] = json!(240);
    let wide = items(wide);
    assert_eq!(
        (wide[0]["code"].as_str(), wide[0]["severity"].as_str()),
        (Some("TEXT_CONTENT_OUTSIDE_BOX"), Some("warning"))
    );
    // Past the column too: the default root clip also cuts it.
    let outer = items(overlay(true, 1500.));
    assert_eq!(outer[0]["code"], "TEXT_CONTENT_OUTSIDE_BOX");
    assert_eq!(outer[0]["severity"], "warning");
    assert_eq!(
        outer[0]["examples"][0]["clipNodeIds"],
        json!(["overlay", "column"])
    );
    // Inside the overlay nothing is reported.
    assert!(items(overlay(true, 100.)).is_empty());
}

#[test]
fn ink_overhang_is_info_up_to_a_tenth_of_an_em_and_at_least_one_and_a_half_px() {
    for (size, ink_x, expected) in [
        (16., -1.14, Some("info")),
        (16., -2., Some("warning")),
        (24., -2., Some("info")),
        (24., -2.5, Some("warning")),
        (16., -0.4, None),
    ] {
        let found = items(glyph(size, ink_x));
        assert_eq!(
            found.first().and_then(|d| d["severity"].as_str()),
            expected,
            "{size} {ink_x}"
        );
        let Some(item) = found.first() else {
            continue;
        };
        assert_eq!(item["code"], "TEXT_CONTENT_OUTSIDE_BOX");
        assert_eq!(item["examples"][0]["ink"]["outsideOwnBox"], true);
        assert_eq!(item["examples"][0]["advance"]["outsideOwnBox"], false);
        if expected == Some("info") {
            assert_eq!(item["inkOnly"], true);
            let tolerance = item["inkTolerance"].as_f64().unwrap();
            assert!((tolerance - (size * 0.1_f64).max(1.5)).abs() < 1e-9);
        } else {
            assert!(item.get("inkOnly").is_none());
        }
    }
}

#[test]
fn ink_overhang_flush_against_a_default_clip_still_warns() {
    // A frame parent clips by default: scene `clip:true` with no `clipAuthored`.
    let mut flush = glyph(16., -1.14);
    flush["nodes"][0]["kind"] = json!("frame");
    flush["nodes"][0]["clip"] = json!(true);
    flush["nodes"][0]["bounds"]["x"] = json!(20);
    let found = items(flush);
    assert_eq!(found[0]["severity"], "warning");
    assert_eq!(found[0]["examples"][0]["clipNodeIds"], json!(["group"]));
}

/// Small ink overhang plus an authored ancestor cut: the info item says both.
#[test]
fn an_authored_cut_with_small_ink_overhang_keeps_the_ink_fields() {
    let mut scene = overlay(true, 1000.);
    scene["nodes"][2]["lines"][0]["inkBounds"]["x"] = json!(-1);
    let found = items(scene);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["code"], "TEXT_CLIPPED_BY_ANCESTOR");
    assert_eq!(found[0]["severity"], "info");
    assert_eq!(found[0]["examples"][0]["ink"]["outsideOwnBox"], true);
    assert_eq!(found[0]["inkOnly"], true);
    assert_eq!(found[0]["inkTolerance"], 1.6);
    let message = found[0]["message"].as_str().unwrap();
    assert!(message.contains("inkTolerance") && message.contains("clip:false"));
    // Without the cut it is the plain ink-only item.
    let mut inside = overlay(true, 100.);
    inside["nodes"][2]["lines"][0]["inkBounds"]["x"] = json!(-1);
    let found = items(inside);
    assert_eq!(found[0]["code"], "TEXT_CONTENT_OUTSIDE_BOX");
    assert_eq!(found[0]["inkOnly"], true);
}

/// 500 info items ahead of one warning in node order: the stored cap and the record keep it.
#[test]
fn info_items_never_push_a_warning_out() {
    let mut scene = overlay(true, 1000.);
    let template = scene["nodes"][2].clone();
    for i in 1..500 {
        let mut node = template.clone();
        node["id"] = json!(format!("info-{i}"));
        scene["nodes"].as_array_mut().unwrap().push(node);
    }
    let mut warning = template;
    warning["id"] = json!("warning");
    warning["parentId"] = json!("column");
    warning["bounds"]["y"] = json!(1500);
    scene["nodes"].as_array_mut().unwrap().push(warning);
    append(&mut scene, &[]);
    let stored = scene["diagnostics"].as_array().unwrap();
    assert_eq!(overflow_items(stored), 500);
    assert_eq!(stored[0]["nodeId"], "warning");
    assert_eq!(stored[0]["severity"], "warning");
    assert_eq!(
        stored[1]["nodeId"], "label",
        "node order holds within a severity"
    );
    assert_eq!(stored[500]["omittedNodes"], 1);
    let shown = reported(&scene["diagnostics"]);
    assert_eq!(shown[0]["nodeId"], "warning");
}

#[test]
fn records_and_pages_count_both_item_codes() {
    let mut scene = overlay(true, 1000.);
    let template = scene["nodes"][2].clone();
    for i in 0..REPORTED {
        let mut node = template.clone();
        node["id"] = json!(format!("default-{i}"));
        node["parentId"] = json!("column");
        node["bounds"]["y"] = json!(1500);
        scene["nodes"].as_array_mut().unwrap().push(node);
    }
    append(&mut scene, &[]);
    let mut stored = scene["diagnostics"].as_array().unwrap().clone();
    assert_eq!(overflow_items(&stored), REPORTED + 1);
    let shown = reported(&scene["diagnostics"]);
    let summary = shown.as_array().unwrap().last().unwrap();
    assert_eq!(
        (
            summary["reportedNodes"].as_u64(),
            summary["omittedNodes"].as_u64()
        ),
        (Some(REPORTED as u64), Some(1))
    );
    let meta = page_overflow(&mut stored, REPORTED, REPORTED).unwrap();
    assert_eq!(meta["total"], REPORTED + 1);
    assert_eq!(overflow_items(&stored), 1);
}

/// A picture has no ancestors of its node, and its edge cuts what passes it by more than the
/// ink overhang that is only info; a clip of the node itself stays strict.
#[test]
fn a_picture_is_cut_by_its_own_edge_and_not_by_what_is_around_its_node() {
    let found = |scene: &Value, root: &str| -> Vec<Value> {
        let told = |d: &Value| json!([d["code"], d["severity"], d["examples"][0]["clipNodeIds"]]);
        of_picture(scene, root, &[]).iter().map(told).collect()
    };
    let cut = |by: Value| vec![json!(["TEXT_CONTENT_OUTSIDE_BOX", "warning", by])];
    // Cut by the overlay in the frame; alone it is whole.
    let scene = overlay(false, 1000.);
    assert_eq!(found(&scene, "column"), cut(json!(["overlay"])));
    assert_eq!(found(&scene, "overlay"), cut(json!(["overlay"])));
    assert!(found(&scene, "label").is_empty());
    // Invisible in the frame, and still what the picture shows.
    let mut unseen = overlay(false, 1000.);
    unseen["nodes"][0]["opacity"] = json!(0);
    assert!(found(&unseen, "column").is_empty());
    assert_eq!(found(&unseen, "overlay"), cut(json!(["overlay"])));

    // The group does not clip: nothing in the frame, but its picture ends at its edge.
    let mut group = glyph(16., 0.);
    group["nodes"][0]["bounds"]["width"] = json!(60);
    assert!(items(group.clone()).is_empty());
    assert_eq!(found(&group, "group"), cut(json!(["group"])));
    // An overhang of 1.14 px of ink past the edge is info; past a clip there it is not.
    let mut flush = glyph(16., -1.14);
    flush["nodes"][0]["bounds"]["x"] = json!(20);
    let info = json!(["TEXT_CONTENT_OUTSIDE_BOX", "info", []]);
    for root in ["group", "label"] {
        assert_eq!(found(&flush, root), std::slice::from_ref(&info));
    }
    flush["nodes"][0]["clip"] = json!(true);
    assert_eq!(found(&flush, "group"), cut(json!(["group"])));
}
