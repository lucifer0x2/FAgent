//! `mask` and `isMask` (Task 65, P7): what a commit accepts and refuses, with the field of each mistake,
//! and what tokens, themes, instances and merge writes make of it.
#[allow(dead_code)]
mod fixture_support;
use fagent_scene_input::{validate::Candidate, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// A frame `screen` in the theme `night` with a node of every kind, and a component `card` whose box
/// `dot` masks the box `tint`, which has a mask as well.
fn project() -> Snapshot {
    let mut snapshot = fixture(0, 0);
    let add = |value: Value| serde_json::from_value(value).unwrap();
    snapshot.tokens.extend([
        add(json!({"id":"ink","name":"Ink","type":"color",
            "value":{"default":"#111111","themes":{"night":"#eeeeee80"}}})),
        add(json!({"id":"half","name":"Half","type":"number",
            "value":{"default":0.5,"themes":{"night":0.25}}})),
    ]);
    let veil = json!({"id":"veil","name":"Veil","kind":"fill","value":"#11182799"});
    snapshot.styles.push(serde_json::from_value(veil).unwrap());
    let box_of = |more: Value| {
        let mut props = json!({"width":100,"height":80});
        let more = more.as_object().unwrap().clone();
        props.as_object_mut().unwrap().extend(more);
        props
    };
    let icon = json!({"component":{"name":"Icon"},"path":"M4 12h16"});
    snapshot.nodes.extend([
        node(
            "card",
            NodeKind::Frame,
            Some("library"),
            box_of(json!({"component":{"name":"Card"}})),
        ),
        node(
            "dot",
            NodeKind::Rectangle,
            Some("card"),
            box_of(json!({"fill":"#fff","isMask":true})),
        ),
        node(
            "tint",
            NodeKind::Rectangle,
            Some("card"),
            box_of(json!({"mask":fade("#000")})),
        ),
        node("icons", NodeKind::Frame, Some("library"), box_of(json!({}))),
        node("icon", NodeKind::Vector, Some("icons"), icon),
        node("home", NodeKind::Page, None, json!({})),
        node(
            "screen",
            NodeKind::Frame,
            Some("home"),
            json!({"width":390,"height":800,"theme":"night"}),
        ),
    ]);
    for (id, kind, props) in [
        ("frame", NodeKind::Frame, box_of(json!({}))),
        ("group", NodeKind::Group, box_of(json!({}))),
        ("box", NodeKind::Rectangle, box_of(json!({}))),
        ("photo", NodeKind::Image, json!({"assetId":"image"})),
        (
            "words",
            NodeKind::Text,
            json!({"text":"Go","styleId":"copy"}),
        ),
        ("star", NodeKind::Vector, json!({"path":"M4 12h16"})),
        ("use", NodeKind::Instance, json!({"componentId":"card"})),
        ("sign", NodeKind::Instance, json!({"componentId":"icon"})),
    ] {
        snapshot.nodes.push(node(id, kind, Some("screen"), props));
    }
    snapshot
}

const LAYERS: [&str; 8] = [
    "frame", "group", "box", "photo", "words", "star", "use", "sign",
];

fn fade(color: &str) -> Value {
    json!({"type":"linear","angle":0,"stops":[[0,color],[1,"#0000"]]})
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
    // In the order in which they were written, which is that of siblings.
    let mut nodes = candidate.nodes;
    let kept = before.nodes.iter().filter_map(|n| nodes.remove(&n.id));
    Ok(Snapshot {
        nodes: kept.collect(),
        styles: candidate.styles.into_values().collect(),
        ..before.clone()
    })
}

/// The properties of node `id` in the theme of its frame.
fn resolved(snapshot: &Snapshot, id: &str) -> Value {
    let nodes = resolved_expanded_nodes(snapshot, "default").unwrap();
    nodes.into_iter().find(|n| n.id == id).unwrap().props
}

/// Where the error of a commit is and what it says.
#[track_caller]
fn refused(id: &str, props: Value) -> (String, String) {
    let error = commit(&[merge(id, props.clone())]).expect_err(&props.to_string());
    (error.field.unwrap_or_default(), error.message)
}

#[test]
fn every_layer_takes_a_mask_and_can_be_one() {
    let ink = json!({"type":"linear","stops":[[0,{"tokenId":"ink"}],[1,"#0000"]],"opacity":{"tokenId":"half"}});
    let night = json!({"type":"linear","stops":[[0,"#eeeeee80"],[1,"#0000"]],"opacity":0.25});
    let paints = [
        (json!("#00000080"), json!("#00000080")),
        (json!({"tokenId":"ink"}), json!("#eeeeee80")),
        (json!({"styleId":"veil"}), json!("#11182799")),
        (
            json!({"type":"solid","color":"#000","opacity":0.5}),
            json!({"type":"solid","color":"#000","opacity":0.5}),
        ),
        (ink, night),
        (
            json!({"type":"image","assetId":"image","fit":"cover"}),
            json!({"type":"image","assetId":"image","fit":"cover"}),
        ),
        (json!("none"), json!("none")),
    ];
    for id in LAYERS {
        for (written, literal) in &paints {
            let snapshot = commit(&[merge(id, json!({"mask":written}))]);
            let snapshot = snapshot.unwrap_or_else(|e| panic!("{id} {written}: {}", e.message));
            assert_eq!(&resolved(&snapshot, id)["mask"], literal, "{id}");
        }
        for kind in [
            json!(true),
            json!(false),
            json!("alpha"),
            json!("luminance"),
        ] {
            let snapshot = commit(&[merge(id, json!({"isMask":kind}))]);
            let snapshot = snapshot.unwrap_or_else(|e| panic!("{id} {kind}: {}", e.message));
            assert_eq!(resolved(&snapshot, id)["isMask"], kind, "{id}");
        }
    }
}

#[test]
fn a_mistake_says_what_to_write() {
    for (props, field, says) in [
        (json!({"mask":["#000"]}), "mask", "one paint"),
        (json!({"mask":{"type":"noise"}}), "mask.type", "no noise"),
        (
            json!({"mask":{"type":"pattern","nodeId":"box"}}),
            "mask.type",
            "a layer with isMask",
        ),
        (json!({"mask":{"type":"mesh"}}), "mask.type", "no mesh"),
        (
            json!({"mask":{"type":"glow"}}),
            "mask.type",
            "solid, linear",
        ),
        (
            json!({"mask":{"type":"linear","stops":[[0,"#000"]]}}),
            "mask.stops",
            "2 to 16",
        ),
        (
            json!({"mask":{"type":"solid","color":"#000","blendMode":"screen"}}),
            "mask.blendMode",
            "only in a list",
        ),
        (
            json!({"mask":{"type":"image","assetId":"gone"}}),
            "mask.assetId",
            "gone",
        ),
        (
            json!({"isMask":"LUMINANCE"}),
            "isMask",
            "Did you mean 'luminance'?",
        ),
        (json!({"isMask":"VECTOR"}), "isMask", "opaque fill"),
        (json!({"isMask":1}), "isMask", "true or"),
        (
            json!({"states":{"hover":{"mask":"#000"}}}),
            "props.states.hover.mask",
            "Unsupported",
        ),
        (
            json!({"states":{"hover":{"isMask":true}}}),
            "props.states.hover.isMask",
            "Unsupported",
        ),
    ] {
        let (at, message) = refused("box", props.clone());
        assert_eq!(at, field, "{props}: {message}");
        assert!(message.contains(says), "{props}: {message}");
    }
    for props in [json!({"mask":"#000"}), json!({"isMask":true})] {
        let (field, _) = refused("home", props);
        assert!(field.starts_with("props."), "not on a page");
    }
    for (key, meant) in [
        ("maskImage", "mask"),
        ("maskType", "isMask"),
        ("clipPath", "isMask"),
    ] {
        let error = commit(&[merge("box", json!({key:"#000"}))]).unwrap_err();
        assert_eq!(error.node.unwrap().suggestion.as_deref(), Some(meant));
    }
}

#[test]
fn overrides_and_merge_writes_replace_a_mask_and_take_it_away() {
    let with = |overrides: Value| commit(&[merge("use", json!({"overrides":overrides}))]).unwrap();
    let master = with(json!({}));
    assert_eq!(resolved(&master, "use/dot")["isMask"], true);
    assert_eq!(resolved(&master, "use/tint")["mask"], fade("#000"));
    let other = with(json!({"tint":{"mask":{"tokenId":"ink"}},"dot":{"isMask":"luminance"}}));
    assert_eq!(resolved(&other, "use/dot")["isMask"], "luminance");
    assert_eq!(resolved(&other, "use/tint")["mask"], "#eeeeee80");
    let none = with(json!({"tint":{"mask":"none"},"dot":{"isMask":false}}));
    assert_eq!(resolved(&none, "use/tint")["mask"], "none");

    // A gradient is a value: it is not mixed with the one that was there.
    let radial = json!({"type":"radial","stops":[[0,"#000"],[1,"#0000"]]});
    let ops = [
        merge("box", json!({"mask":fade("#fff")})),
        merge("box", json!({"mask":radial})),
    ];
    assert_eq!(resolved(&commit(&ops).unwrap(), "box")["mask"], radial);
    let ops = [&ops[..1], &[merge("box", json!({"mask":null}))]].concat();
    assert!(resolved(&commit(&ops).unwrap(), "box")
        .get("mask")
        .is_none());
}

fn scene(snapshot: &Snapshot, frame: &str) -> Value {
    let options = SceneOptions {
        frame_id: frame.into(),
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

/// Designs without any of it keep their scene bytes and cache keys, and those where it says nothing as
/// well. The image of a mask is an asset of the scene.
#[test]
fn a_scene_has_it_only_where_it_masks() {
    let find = |scene: &Value, id: &str| {
        let nodes = scene["nodes"].as_array().unwrap();
        nodes.iter().find(|n| n["id"] == id).unwrap().clone()
    };
    let with = |ops: &[Operation]| {
        let mut snapshot = commit(ops).unwrap();
        // Nothing here to measure texts with.
        snapshot.nodes.retain(|n| n.id != "words");
        snapshot
    };
    let plain = scene(&with(&[]), "screen");
    assert_eq!(
        plain.to_string().to_lowercase().matches("mask").count(),
        2,
        "in the component"
    );
    let nothing = json!({"mask":"none","isMask":false});
    let ops = ["box", "star", "frame", "photo"].map(|id| merge(id, nothing.clone()));
    let same = scene(&with(&ops), "screen");
    assert_eq!(same["nodes"], plain["nodes"]);
    assert_eq!(
        same["provenance"]["sourceSceneKey"],
        plain["provenance"]["sourceSceneKey"]
    );

    let look = json!({"mask":{"type":"image","assetId":"image","opacity":0.5},"isMask":true});
    let mut snapshot = with(&[merge("frame", look)]);
    snapshot.nodes.retain(|n| n.id != "photo");
    let shown = scene(&snapshot, "screen");
    assert_eq!(find(&shown, "frame")["isMask"], "alpha");
    let mask = json!({"type":"image","assetId":"image","fit":"cover","opacity":0.5});
    assert_eq!(find(&shown, "frame")["mask"], mask);
    assert_eq!(shown["assets"][0]["id"], "image");
    assert_ne!(
        shown["provenance"]["sourceSceneKey"],
        plain["provenance"]["sourceSceneKey"]
    );

    // Drawn by itself it masks nothing, and is seen through its own.
    let alone = find(&scene(&snapshot, "frame"), "frame");
    assert!(alone.get("isMask").is_none());
    assert_eq!(alone["mask"], mask);
}
