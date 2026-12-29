//! `effects` (Task 65): what a commit accepts and refuses, with the field of each mistake, and what
//! tokens, themes, states, instances and merge writes make of it.
mod fixture_support;
use fagent_scene_input::{validate::Candidate, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// A frame `screen` with a node of every kind, an icon and a component `card` with a box `glass`.
fn project() -> Snapshot {
    let mut snapshot = fixture(0, 0);
    let token = json!({"id":"frost","name":"frost","type":"dimension",
        "value":{"default":20,"themes":{"night":32}}});
    snapshot.tokens.push(serde_json::from_value(token).unwrap());
    let ink = json!({"id":"ink","name":"ink","type":"color","value":"#111827"});
    snapshot.tokens.push(serde_json::from_value(ink).unwrap());
    let half = json!({"id":"half","name":"half","type":"number","value":0.5});
    snapshot.tokens.push(serde_json::from_value(half).unwrap());
    let sized = json!({"width":100,"height":80});
    let icon = json!({"component":{"name":"Icon"},"path":"M4 12h16"});
    snapshot.nodes.extend([
        node(
            "card",
            NodeKind::Frame,
            Some("library"),
            json!({"component":{"name":"Card"},
            "width":100,"height":80}),
        ),
        node(
            "glass",
            NodeKind::Rectangle,
            Some("card"),
            json!({"width":100,"height":20,
            "effects":[{"type":"backdrop-blur","radius":8}]}),
        ),
        node(
            "icons",
            NodeKind::Frame,
            Some("library"),
            json!({"width":100,"height":80}),
        ),
        node(
            "icons",
            NodeKind::Frame,
            Some("library"),
            json!({"width":100,"height":80}),
        ),
        node("icon", NodeKind::Vector, Some("icons"), icon),
        node("home", NodeKind::Page, None, json!({})),
        node(
            "screen",
            NodeKind::Frame,
            Some("home"),
            json!({"width":390,"height":800,"theme":"night"}),
        ),
        node("frame", NodeKind::Frame, Some("screen"), sized.clone()),
        node("group", NodeKind::Group, Some("screen"), sized.clone()),
        node("box", NodeKind::Rectangle, Some("screen"), sized),
        node(
            "photo",
            NodeKind::Image,
            Some("screen"),
            json!({"assetId":"image"}),
        ),
        node(
            "words",
            NodeKind::Text,
            Some("screen"),
            json!({"text":"Go","styleId":"copy"}),
        ),
        node(
            "star",
            NodeKind::Vector,
            Some("screen"),
            json!({"path":"M4 12h16"}),
        ),
        node(
            "use",
            NodeKind::Instance,
            Some("screen"),
            json!({"componentId":"card"}),
        ),
        node(
            "sign",
            NodeKind::Instance,
            Some("screen"),
            json!({"componentId":"icon"}),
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
    let mut changed = BTreeSet::new();
    for (index, op) in ops.iter().enumerate() {
        candidate.apply(op, &mut changed).map_err(|e| e.at(index))?;
    }
    candidate.validate()?;
    Ok(Snapshot {
        nodes: candidate.nodes.into_values().collect(),
        ..before
    })
}

fn set(id: &str, effects: Value) -> Result<Snapshot> {
    commit(&[merge(id, json!({ "effects": effects }))])
}

/// The effects of node `id` in the theme of its frame.
fn resolved(snapshot: &Snapshot, id: &str) -> Value {
    let nodes = resolved_expanded_nodes(snapshot, "default").unwrap();
    let node = nodes.iter().find(|n| n.id == id).unwrap();
    node.props["effects"].clone()
}

fn blur(radius: Value) -> Value {
    json!({"type":"blur","radius":radius})
}

fn backdrop(radius: Value) -> Value {
    json!({"type":"backdrop-blur","radius":radius})
}

#[test]
fn every_layer_takes_a_blur_and_every_box_a_backdrop() {
    let both = json!([backdrop(json!(12.5)), blur(json!({"tokenId":"frost"}))]);
    for id in ["frame", "group", "box", "photo", "use"] {
        let snapshot = set(id, both.clone()).unwrap_or_else(|e| panic!("{id}: {}", e.message));
        let resting = json!([backdrop(json!(12.5)), blur(json!(32))]);
        assert_eq!(
            resolved(&snapshot, id),
            resting,
            "{id}: resolved in the night theme"
        );
        let authored = snapshot.nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(authored.props["effects"], both, "{id}: kept as written");
    }
    for id in ["words", "star", "sign"] {
        for radius in [json!(0), json!(250), json!({"tokenId":"frost"})] {
            assert!(set(id, json!([blur(radius)])).is_ok(), "{id}");
        }
    }
    assert!(set("box", json!([])).is_ok());
}

#[test]
fn a_blur_grows_and_glass_takes_tokens() {
    let growing = json!([{"type":"backdrop-blur","radius":[0, {"tokenId":"frost"}],"angle":{"tokenId":"half"}},
        {"type":"blur","radius":[{"tokenId":"frost"}, 0]}]);
    let glass = json!([{"type":"glass","radius":{"tokenId":"frost"},"depth":{"tokenId":"frost"},
        "refraction":{"tokenId":"half"},"splay":0,"lightAngle":-45}]);
    let snapshot = set("box", growing.clone()).unwrap();
    assert_eq!(
        resolved(&snapshot, "box"),
        json!([{"type":"backdrop-blur","radius":[0, 32],"angle":0.5},
            {"type":"blur","radius":[32, 0]}])
    );
    let authored = snapshot.nodes.iter().find(|n| n.id == "box").unwrap();
    assert_eq!(authored.props["effects"], growing, "kept as written");
    let snapshot = set("use", glass).unwrap();
    assert_eq!(
        resolved(&snapshot, "use"),
        json!([{"type":"glass","radius":32,"depth":32,"refraction":0.5,"splay":0,
            "lightAngle":-45}])
    );
    assert!(set("box", json!([{"type":"glass"}, blur(json!([0, 4]))])).is_ok());
}

#[test]
fn mistakes_name_their_place_and_what_would_be_right() {
    let of = |id: &str, effects: Value| {
        let e = set(id, effects.clone()).err();
        let e = e.unwrap_or_else(|| panic!("accepted: {effects}"));
        (e.field.unwrap_or_default(), e.message)
    };
    let kinds = "blur or backdrop-blur";
    for (effects, field, message) in [
        (blur(json!(4)), "effects", kinds),
        (json!("blur"), "effects", kinds),
        (json!(["blur"]), "effects[0]", "object with a type"),
        (json!([{"radius":4}]), "effects[0].type", kinds),
        (
            json!([{"type":"glow","radius":4}]),
            "effects[0].type",
            kinds,
        ),
        (json!([{"type":"blur"}]), "effects[0].radius", "0..250"),
        (json!([blur(json!(251))]), "effects[0].radius", "0..250"),
        (json!([blur(json!(-1))]), "effects[0].radius", "0..250"),
        (json!([blur(json!("8px"))]), "effects[0].radius", "0..250"),
        (
            json!([blur(json!([0]))]),
            "effects[0].radius",
            "[start, end]",
        ),
        (
            json!([blur(json!([0, 8, 4]))]),
            "effects[0].radius",
            "[start, end]",
        ),
        (
            json!([blur(json!([0, 251]))]),
            "effects[0].radius",
            "0..250",
        ),
        (
            json!([blur(json!([0, {"tokenId":"ink"}]))]),
            "effects[0].radius[1]",
            "type",
        ),
        (
            json!([{"type":"blur","radius":[0, 4],"angle":400}]),
            "effects[0].angle",
            "-360..360",
        ),
        (
            json!([{"type":"texture","size":4,"radius":[0, 4]}]),
            "effects[0].radius",
            "0..50",
        ),
        (
            json!([{"type":"glass","radius":[0, 4]}]),
            "effects[0].radius",
            "0..250",
        ),
        (
            json!([{"type":"glass","depth":201}]),
            "effects[0].depth",
            "0..200",
        ),
        (
            json!([{"type":"glass","refraction":80}]),
            "effects[0].refraction",
            "0..1",
        ),
        (
            json!([{"type":"glass","lightAngle":"top"}]),
            "effects[0].lightAngle",
            "-360..360",
        ),
        (
            json!([{"type":"glass","frost":4}]),
            "effects[0].frost",
            "takes type, radius, refraction",
        ),
        (
            json!([backdrop(json!(4)), {"type":"glass"}]),
            "effects[1].type",
            "not both",
        ),
        (
            json!([blur(json!(2)), {"type":"backdrop-blur","radius":1,"sigma":2}]),
            "effects[1].sigma",
            "takes type, radius, angle",
        ),
        (
            json!([blur(json!(2)), blur(json!(3))]),
            "effects[1].type",
            "one effect of each type",
        ),
        (
            json!([blur(json!({"tokenId":"none"}))]),
            "effects[0].radius",
            "",
        ),
        (
            json!([blur(json!({"tokenId":"ink"}))]),
            "effects[0].radius",
            "type",
        ),
    ] {
        let (at, said) = of("box", effects.clone());
        assert_eq!(at, field, "{effects}: {said}");
        assert!(said.contains(message), "{effects}: {said}");
    }
    // What has no box cannot show what is behind it.
    for (id, kind) in [("words", "text"), ("star", "vector"), ("sign", "vector")] {
        for effect in [backdrop(json!(4)), json!({"type":"glass"})] {
            let (at, said) = of(id, json!([effect]));
            assert_eq!(at, "effects[0].type", "{id}");
            assert!(
                said.contains(&format!("put the {kind} in a frame")),
                "{said}"
            );
        }
    }
    let error = commit(&[merge("home", json!({"effects":[blur(json!(4))]}))])
        .err()
        .unwrap();
    assert_eq!(
        error.field.as_deref(),
        Some("props.effects"),
        "not on a page"
    );
    let error = commit(&[merge("box", json!({"backdropFilter":4}))])
        .err()
        .unwrap();
    let node = error.node.unwrap();
    assert_eq!(node.suggestion.as_deref(), Some("effects"));
}

#[test]
fn a_state_an_override_and_a_merge_write_replace_the_list() {
    let states = |id: &str, effects: Value| {
        commit(&[merge(id, json!({"states":{"hover":{"effects":effects}}}))])
    };
    for id in ["box", "words", "star", "use", "sign"] {
        let snapshot = states(id, json!([blur(json!({"tokenId":"frost"}))])).unwrap();
        let nodes = resolved_expanded_nodes(&snapshot, "default").unwrap();
        let node = nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(
            node.props["states"]["hover"]["effects"],
            json!([blur(json!(32))]),
            "{id}"
        );
    }
    let error = states("box", json!([{"type":"blur","radius":900}]))
        .err()
        .unwrap();
    assert_eq!(
        error.field.as_deref(),
        Some("props.states.hover.effects[0].radius")
    );
    let error = states("star", json!([backdrop(json!(9))])).err().unwrap();
    assert_eq!(
        error.field.as_deref(),
        Some("props.states.hover.effects[0].type")
    );

    let patch = |effects: Value| {
        commit(&[merge(
            "use",
            json!({"overrides":{"glass":{"effects":effects}}}),
        )])
    };
    let snapshot = patch(json!([blur(json!({"tokenId":"frost"}))])).unwrap();
    assert_eq!(resolved(&snapshot, "use/glass"), json!([blur(json!(32))]));
    assert_eq!(resolved(&patch(json!([])).unwrap(), "use/glass"), json!([]));
    assert_eq!(
        resolved(&project(), "use/glass"),
        json!([backdrop(json!(8))])
    );
    let error = patch(json!([{"type":"blur"}])).err().unwrap();
    let field = error.field.unwrap();
    assert!(
        field.starts_with("props.overrides.glass.effects"),
        "{field}"
    );

    // A list is a value: it is never merged with the one before.
    let ops = [
        merge(
            "box",
            json!({"effects":[blur(json!(4)), backdrop(json!(5))]}),
        ),
        merge("box", json!({"effects":[blur(json!(6))]})),
    ];
    assert_eq!(
        resolved(&commit(&ops).unwrap(), "box"),
        json!([blur(json!(6))])
    );
    // Nor by a write without `merge`.
    let ops = [
        merge(
            "box",
            json!({"effects":[blur(json!(4)), backdrop(json!(5))]}),
        ),
        update("box", json!({"effects":[]})),
    ];
    assert_eq!(resolved(&commit(&ops).unwrap(), "box"), json!([]));
}

/// Designs without it keep their scene bytes and cache keys.
#[test]
fn effects_are_in_a_scene_only_when_they_show() {
    let input = |snapshot: &Snapshot| {
        let options = SceneOptions {
            frame_id: "screen".into(),
            width: 390.0,
            height: 800.0,
            theme: "default".into(),
            state: "default".into(),
        };
        make_input(snapshot, &options).unwrap()
    };
    let mut plain = project();
    plain
        .nodes
        .retain(|n| !["words", "use"].contains(&n.id.as_str()));
    let layout = |snapshot: &Snapshot| {
        let input: fagent_layout::LayoutInput = serde_json::from_value(input(snapshot)).unwrap();
        let step = fagent_layout::compute(&input, &Default::default()).unwrap();
        let fagent_layout::LayoutStep::Ready { scene } = step else {
            panic!("nothing to measure");
        };
        serde_json::to_value(scene).unwrap()
    };
    let before = layout(&plain);
    assert!(!before.to_string().contains("effects"));
    let mut with = |effects: Value| {
        let node = plain.nodes.iter_mut().find(|n| n.id == "box").unwrap();
        node.props["effects"] = effects;
        let scene = layout(&plain);
        let nodes = scene["nodes"].as_array().unwrap();
        nodes.iter().find(|n| n["id"] == "box").unwrap().clone()
    };
    let shown = with(json!([backdrop(json!(0)), blur(json!(3))]));
    assert_eq!(shown["effects"], json!([blur(json!(3.0))]));
    // As much at both ends is one blur.
    let even = with(json!([{"type":"blur","radius":[3, 3],"angle":45}]));
    assert_eq!(even["effects"], shown["effects"]);
    // What is not written is in the scene, so that no reader has to know it.
    let growing = with(json!([blur(json!([3, 0])), {"type":"glass","depth":8}]));
    assert_eq!(
        growing["effects"],
        json!([{"type":"blur","radius":[3.0, 0.0],"angle":180.0},
            {"type":"glass","radius":3.0,"refraction":0.8_f32,"depth":8.0,"dispersion":0.3_f32,
                "lightIntensity":0.8_f32,"lightAngle":-45.0,"splay":0.2_f32}])
    );
    let flat = json!({"type":"glass","radius":0,"refraction":0,"lightIntensity":0});
    for nothing in [
        json!([]),
        json!([blur(json!(0))]),
        json!([blur(json!([0, 0]))]),
        json!([flat]),
    ] {
        assert!(with(nothing).get("effects").is_none());
    }
}
