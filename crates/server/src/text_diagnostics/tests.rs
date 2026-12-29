use super::*;
use serde_json::{json, Value};

fn scene(ink: Value) -> Value {
    json!({"diagnostics":[],"provenance":{"sourceSceneKey":"key","viewport":{"width":100,"height":80},"fontManifestHash":"hash"},"nodes":[
        {"id":"frame","parentId":null,"kind":"frame","clip":true,"bounds":{"x":0,"y":0,"width":100,"height":80}},
        {"id":"label","parentId":"frame","kind":"text","fontId":"font","bounds":{"x":10,"y":10,"width":20,"height":10},"lines":[{"x":0,"y":8,"width":35,"inkBounds":ink}]}]})
}

#[test]
fn advance_and_ink_are_separate_bounded_measured_evidence() {
    let mut value = scene(json!({"x":-2,"y":-9,"width":18,"height":12}));
    append(&mut value, &[]);
    let d = &value["diagnostics"][0];
    assert_eq!(d["code"], "TEXT_CONTENT_OUTSIDE_BOX");
    assert_eq!(d["examples"][0]["advance"]["width"].as_f64(), Some(35.));
    assert_eq!(d["examples"][0]["ink"]["width"].as_f64(), Some(18.));
    assert_eq!(d["inkEvidence"], "measured");
    assert_eq!(d["sourceSceneKey"], "key");
    assert!(d.get("provenance").is_none());
    let summary = &value["diagnostics"][1];
    assert_eq!(summary["code"], "TEXT_OVERFLOW_SUMMARY");
    assert_eq!(summary["sourceSceneKey"], "key");
    assert_eq!(summary["provenance"], value["provenance"]);
    assert_eq!(
        (
            summary["reportedNodes"].as_u64(),
            summary["omittedNodes"].as_u64()
        ),
        (Some(1), Some(0))
    );
    assert_eq!(value["diagnostics"].as_array().unwrap().len(), 2);
    assert!(!d.to_string().contains("text\":"));
    let mut absent = scene(Value::Null);
    append(&mut absent, &["label".into()]);
    assert_eq!(absent["diagnostics"][0]["inkEvidence"], "unavailable");
    assert_eq!(absent["diagnostics"][0]["severity"], "info");
    assert_eq!(absent["diagnostics"][0]["intentionalOverflow"], true);
}

#[test]
fn fitting_advance_can_have_ink_overhang_or_be_clean() {
    let mut clean = scene(json!({"x":0,"y":-7,"width":15,"height":8}));
    clean["nodes"][1]["lines"][0]["width"] = json!(15);
    append(&mut clean, &[]);
    assert_eq!(clean["diagnostics"], json!([]));
    clean["nodes"][1]["lines"][0]["inkBounds"]["x"] = json!(-2);
    append(&mut clean, &[]);
    let evidence = &clean["diagnostics"][0]["examples"][0];
    assert_eq!(evidence["advance"]["outsideOwnBox"], false);
    assert_eq!(evidence["ink"]["outsideOwnBox"], true);
}

#[test]
fn ancestor_clip_is_evidence_even_when_own_box_fits_and_hidden_text_is_ignored() {
    let mut value = scene(json!({"x":0,"y":-7,"width":15,"height":8}));
    value["nodes"][1]["bounds"] = json!({"x":80,"y":10,"width":100,"height":100});
    append(&mut value, &[]);
    let example = &value["diagnostics"][0]["examples"][0];
    assert_eq!(example["advance"]["outsideOwnBox"], false);
    assert_eq!(example["ink"]["outsideOwnBox"], false);
    assert_eq!(example["clipNodeIds"], json!(["frame"]));
    assert_eq!(
        value["diagnostics"][0]["severity"], "warning",
        "frames clip by default"
    );
    // FB-36: the same cut by an authored clip:true is info under its own code.
    value["diagnostics"] = json!([]);
    value["nodes"][0]["clipAuthored"] = json!(true);
    append(&mut value, &[]);
    let item = &value["diagnostics"][0];
    assert_eq!(item["code"], "TEXT_CLIPPED_BY_ANCESTOR");
    assert_eq!(item["severity"], "info");
    assert_eq!(item["examples"][0]["clipNodeIds"], json!(["frame"]));
    assert_eq!(value["diagnostics"][1]["reportedNodes"], 1);
    value["diagnostics"] = json!([]);
    value["nodes"][0]["opacity"] = json!(0);
    append(&mut value, &[]);
    assert_eq!(value["diagnostics"], json!([]));
}

#[test]
fn many_overflows_have_bounded_examples_and_an_explicit_omission_summary() {
    let mut value = scene(Value::Null);
    let mut template = value["nodes"][1].clone();
    template["lines"] = json!(vec![template["lines"][0].clone(); 4]);
    for i in 0..14 {
        template["id"] = json!(format!("text-{i}"));
        value["nodes"]
            .as_array_mut()
            .unwrap()
            .push(template.clone());
    }
    append(&mut value, &[]);
    // FB-32: the scene stores all 15 items; the record view shows 12 and counts the rest.
    let stored = value["diagnostics"].as_array().unwrap();
    assert_eq!(stored.len(), 16);
    assert_eq!(stored[15]["reportedNodes"], 15);
    assert_eq!(stored[15]["omittedNodes"], 0);
    let shown = crate::text_diagnostics::reported(&value["diagnostics"]);
    let issues = shown.as_array().unwrap();
    assert_eq!(issues.len(), 13);
    assert_eq!(issues[1]["outsideLineCount"], 4);
    assert_eq!(issues[1]["examples"].as_array().unwrap().len(), 2);
    assert_eq!(issues[12]["code"], "TEXT_OVERFLOW_SUMMARY");
    assert_eq!(issues[12]["omittedNodes"], 3);
    assert_eq!(issues[12]["reportedNodes"], 12);
    let with_provenance = issues.iter().filter(|i| i.get("provenance").is_some());
    assert_eq!(with_provenance.count(), 1);
}

/// FB-32: a job stores at most 500 items; its summary counts the rest.
#[test]
fn stored_items_are_capped_at_500_with_a_count_beyond() {
    let mut value = scene(Value::Null);
    let mut template = value["nodes"][1].clone();
    for i in 0..501 {
        template["id"] = json!(format!("text-{i}"));
        value["nodes"]
            .as_array_mut()
            .unwrap()
            .push(template.clone());
    }
    append(&mut value, &[]);
    let stored = value["diagnostics"].as_array().unwrap();
    assert_eq!(stored.len(), 501);
    assert_eq!(stored[500]["reportedNodes"], 500);
    assert_eq!(stored[500]["omittedNodes"], 2);
}

/// A label that stands upright in a narrow bar is laid out across it, and one that fits as it is laid out may
/// reach out of the bar once it is turned.
#[test]
fn a_turned_text_is_cut_where_it_is_seen() {
    let label = |bounds: Value, look: Value| {
        let mut value = scene(json!({"x":0,"y":-7,"width":60,"height":8}));
        value["nodes"][0]["bounds"] = json!({"x":0,"y":0,"width":20,"height":80});
        value["nodes"][1]["lines"][0]["width"] = json!(60);
        value["nodes"][1]["bounds"] = bounds;
        let look = look.as_object().unwrap().clone();
        value["nodes"][1].as_object_mut().unwrap().extend(look);
        append(&mut value, &[]);
        value["diagnostics"].as_array().unwrap().len()
    };
    let across = json!({"x":-20,"y":34,"width":60,"height":12});
    assert_eq!(label(across.clone(), json!({})), 2, "and the summary");
    assert_eq!(label(across.clone(), json!({"rotate":90})), 0);
    assert_eq!(label(across.clone(), json!({"rotate":-90,"flip":"x"})), 0);
    assert_eq!(label(across, json!({"rotate":45})), 2);

    // In a turned bar an upright one is seen as it is laid out there.
    let mut value = scene(json!({"x":0,"y":-7,"width":15,"height":8}));
    value["nodes"][1]["lines"][0]["width"] = json!(15);
    value["nodes"][0]["rotate"] = json!(30);
    append(&mut value, &[]);
    assert_eq!(value["diagnostics"], json!([]));
}
