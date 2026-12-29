//! `adjust` (Task 65, P7) on image nodes and in image paints: what a commit accepts and refuses, and what
//! tokens, instances, merge writes and scenes make of it.
#[allow(dead_code)]
mod fixture_support;
use fagent_scene_input::{validate::Candidate, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// A frame with an image and a box, and a component with an adjusted image.
fn project() -> Snapshot {
    let mut snapshot = fixture(0, 0);
    let half = json!({"id":"half","name":"Half","type":"number",
        "value":{"default":0.5,"themes":{"night":-0.25}}});
    snapshot.tokens.push(serde_json::from_value(half).unwrap());
    let sized = |more: Value| {
        let mut props = json!({"width":100,"height":80});
        let more = more.as_object().unwrap().clone();
        props.as_object_mut().unwrap().extend(more);
        props
    };
    let faded = json!({"assetId":"image","adjust":{"saturation":-1,"exposure":0.25}});
    snapshot.nodes.extend([
        node(
            "card",
            NodeKind::Frame,
            Some("library"),
            sized(json!({"component":{"name":"Card"}})),
        ),
        node("avatar", NodeKind::Image, Some("card"), sized(faded)),
        node("home", NodeKind::Page, None, json!({})),
        node(
            "screen",
            NodeKind::Frame,
            Some("home"),
            json!({"width":390,"height":800,"theme":"night"}),
        ),
        node(
            "photo",
            NodeKind::Image,
            Some("screen"),
            sized(json!({"assetId":"image"})),
        ),
        node("box", NodeKind::Rectangle, Some("screen"), sized(json!({}))),
        node(
            "use",
            NodeKind::Instance,
            Some("screen"),
            json!({"componentId":"card"}),
        ),
    ]);
    snapshot
}

fn merge(id: &str, props: Value) -> Operation {
    Operation::UpdateNode {
        id: id.into(),
        props,
        merge: true,
    }
}

/// Applies `ops` and validates the result in full, as a commit does.
fn commit(ops: &[Operation]) -> Result<Snapshot> {
    let before = project();
    let mut candidate = Candidate::from_snapshot(&before);
    for (index, op) in ops.iter().enumerate() {
        let applied = candidate.apply(op, &mut BTreeSet::new());
        applied.map_err(|e| e.at(index))?;
    }
    candidate.validate()?;
    Ok(Snapshot {
        nodes: candidate.nodes.into_values().collect(),
        ..before
    })
}

fn resolved(snapshot: &Snapshot, id: &str) -> Value {
    let nodes = resolved_expanded_nodes(snapshot, "default").unwrap();
    nodes.into_iter().find(|n| n.id == id).unwrap().props
}

fn image(adjust: Value) -> Value {
    json!({"type":"image","assetId":"image","adjust":adjust})
}

#[test]
fn sliders_take_numbers_and_tokens_on_nodes_and_in_paints() {
    let sliders = json!({"exposure":0.1,"contrast":-1,"saturation":1,"temperature":{"tokenId":"half"},
        "tint":0,"highlights":-0.3,"shadows":{"tokenId":"half"}});
    let mut night = sliders.clone();
    (night["temperature"], night["shadows"]) = (json!(-0.25), json!(-0.25));
    let snapshot = commit(&[
        merge("photo", json!({"adjust":sliders})),
        merge(
            "box",
            json!({"fill":["#fff", image(sliders.clone())],"mask":image(json!({}))}),
        ),
    ]);
    let snapshot = snapshot.unwrap();
    assert_eq!(resolved(&snapshot, "photo")["adjust"], night);
    assert_eq!(resolved(&snapshot, "box")["fill"][1]["adjust"], night);
}

#[test]
fn a_mistake_names_the_slider() {
    for (props, field, says) in [
        (
            json!({"adjust":{"exposure":1.5}}),
            "adjust.exposure",
            "range",
        ),
        (
            json!({"adjust":{"brightness":0.5}}),
            "adjust.brightness",
            "Did you mean 'exposure'?",
        ),
        (
            json!({"adjust":{"grayscale":1}}),
            "adjust.grayscale",
            "'saturation: -1'",
        ),
        (
            json!({"adjust":{"blur":1}}),
            "adjust.blur",
            "exposure, contrast, saturation",
        ),
        (json!({"adjust":{"tint":"left"}}), "adjust.tint", "number"),
        (
            json!({"adjust":{"tint":{"tokenId":"none"}}}),
            "adjust.tint",
            "none",
        ),
        (json!({"adjust":[0.5]}), "adjust", "an object"),
        (
            json!({"states":{"hover":{"adjust":{}}}}),
            "props.states.hover.adjust",
            "Unsupported",
        ),
    ] {
        let error = commit(&[merge("photo", props.clone())]).expect_err(&props.to_string());
        assert_eq!(
            error.field.as_deref(),
            Some(field),
            "{props}: {}",
            error.message
        );
        assert!(error.message.contains(says), "{props}: {}", error.message);
    }
    let error = commit(&[merge("box", json!({"fill":image(json!({"hue":1}))}))]).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("fill.adjust.hue"));
    assert!(error.message.contains("'tint'"), "{}", error.message);
    let error = commit(&[merge("box", json!({"adjust":{}}))]).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("props.adjust"), "not on a box");
    let error = commit(&[merge("photo", json!({"brightness":1}))]).unwrap_err();
    assert_eq!(error.node.unwrap().suggestion.as_deref(), Some("adjust"));
}

#[test]
fn overrides_and_merge_writes_change_single_sliders() {
    let with = |overrides: Value| commit(&[merge("use", json!({"overrides":overrides}))]).unwrap();
    let warm = with(json!({"avatar":{"adjust":{"temperature":0.4,"exposure":0}}}));
    let expected = json!({"saturation":-1,"exposure":0,"temperature":0.4});
    assert_eq!(resolved(&warm, "use/avatar")["adjust"], expected);

    let ops = [
        merge("photo", json!({"adjust":{"tint":0.2,"shadows":0.5}})),
        merge("photo", json!({"adjust":{"tint":null,"contrast":0.1}})),
    ];
    let expected = json!({"shadows":0.5,"contrast":0.1});
    assert_eq!(
        resolved(&commit(&ops).unwrap(), "photo")["adjust"],
        expected
    );
    // A paint is a value: the whole of it is replaced.
    let ops = [
        merge("box", json!({"fill":image(json!({"tint":0.2}))})),
        merge("box", json!({"fill":image(json!({"shadows":0.2}))})),
    ];
    let expected = json!({"shadows":0.2});
    assert_eq!(
        resolved(&commit(&ops).unwrap(), "box")["fill"]["adjust"],
        expected
    );
}

fn scene(snapshot: &Snapshot) -> Value {
    let options = SceneOptions {
        frame_id: "screen".into(),
        width: 390.,
        height: 800.,
        theme: "default".into(),
        state: "default".into(),
    };
    let input = make_input(snapshot, &options).unwrap();
    let input: fagent_layout::LayoutInput = serde_json::from_value(input).unwrap();
    let step = fagent_layout::compute(&input, &Default::default()).unwrap();
    let fagent_layout::LayoutStep::Ready { scene } = step else {
        panic!("nothing to measure");
    };
    serde_json::to_value(scene).unwrap()
}

/// Without a slider off its middle an image keeps its scene bytes and cache key.
#[test]
fn a_scene_has_only_the_sliders_that_are_moved() {
    let find = |scene: &Value, id: &str| {
        let nodes = scene["nodes"].as_array().unwrap();
        nodes.iter().find(|n| n["id"] == id).unwrap().clone()
    };
    let plain = scene(&commit(&[]).unwrap());
    let still = commit(&[merge("photo", json!({"adjust":{"tint":0,"exposure":0}}))]).unwrap();
    let still = scene(&still);
    assert_eq!(still["nodes"], plain["nodes"]);
    assert_eq!(
        still["provenance"]["sourceSceneKey"],
        plain["provenance"]["sourceSceneKey"]
    );
    assert!(find(&plain, "photo").get("adjust").is_none());
    assert_eq!(
        find(&plain, "use/avatar")["adjust"],
        json!({"exposure":0.25,"saturation":-1.0})
    );

    let moved = commit(&[
        merge("photo", json!({"adjust":{"tint":0,"contrast":0.5}})),
        merge(
            "box",
            json!({"fill":image(json!({"tint":0,"contrast":0.5}))}),
        ),
    ]);
    let moved = scene(&moved.unwrap());
    let half = json!({"contrast":0.5});
    assert_eq!(find(&moved, "photo")["adjust"], half);
    assert_eq!(find(&moved, "box")["extraFills"][0]["adjust"], half);
    assert_ne!(
        moved["provenance"]["sourceSceneKey"],
        plain["provenance"]["sourceSceneKey"]
    );
}
