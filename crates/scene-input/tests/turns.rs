//! `rotate`, `flip` and `repeat` (Task 65, P8): what a commit accepts and refuses, with the field of each
//! mistake, what tokens, instances and merge writes make of it, and what a scene has.
#[allow(dead_code)]
mod fixture_support;
use fagent_scene_input::{validate::Candidate, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// A frame `screen` in the theme `night` with a node of every kind, and a component `card` with a box `dot`
/// that is turned and a group `row` that is repeated.
fn project() -> Snapshot {
    let mut snapshot = fixture(0, 0);
    let add = |value: Value| serde_json::from_value(value).unwrap();
    snapshot.tokens.extend([
        add(json!({"id":"tilt","name":"Tilt","type":"number",
            "value":{"default":15,"themes":{"night":-30}}})),
        add(json!({"id":"step","name":"Step","type":"dimension",
            "value":{"default":8,"themes":{"night":12}}})),
    ]);
    let box_of = |more: Value| {
        let mut props = json!({"width":100,"height":80});
        let more = more.as_object().unwrap().clone();
        props.as_object_mut().unwrap().extend(more);
        props
    };
    let icon = json!({"component":{"name":"Icon"},"path":"M4 12h16"});
    let three = json!({"type":"linear","count":3,"offset":[10,0]});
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
            box_of(json!({"rotate":45,"flip":"x"})),
        ),
        node(
            "row",
            NodeKind::Group,
            Some("card"),
            box_of(json!({"repeat":three})),
        ),
        node("one", NodeKind::Rectangle, Some("row"), box_of(json!({}))),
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

fn merge(id: &str, props: Value) -> Operation {
    Operation::UpdateNode {
        id: id.into(),
        props,
        merge: true,
    }
}

fn create(id: &str, kind: NodeKind, parent: &str, props: Value) -> Operation {
    Operation::CreateNode {
        id: id.into(),
        kind,
        parent_id: Some(parent.into()),
        props,
        index: None,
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
    let mut nodes = candidate.nodes;
    // In the order in which they were written, which is that of siblings.
    let kept: Vec<Node> = (before.nodes.iter())
        .filter_map(|n| nodes.remove(&n.id))
        .collect();
    Ok(Snapshot {
        nodes: kept.into_iter().chain(nodes.into_values()).collect(),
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
fn refused(ops: &[Operation]) -> (String, String) {
    let error = commit(ops).expect_err("refused");
    (error.field.unwrap_or_default(), error.message)
}

#[test]
fn every_layer_turns_and_flips_and_containers_repeat() {
    for id in LAYERS {
        for (written, literal) in [
            (json!(-90), json!(-90)),
            (json!(12.5), json!(12.5)),
            (json!(360), json!(360)),
            (json!({"tokenId":"tilt"}), json!(-30)),
        ] {
            let snapshot = commit(&[merge(id, json!({"rotate":written}))]);
            let snapshot = snapshot.unwrap_or_else(|e| panic!("{id} {written}: {}", e.message));
            assert_eq!(resolved(&snapshot, id)["rotate"], literal, "{id}");
        }
        for flip in ["x", "y", "xy", "none"] {
            let snapshot = commit(&[merge(id, json!({"flip":flip}))]);
            let snapshot = snapshot.unwrap_or_else(|e| panic!("{id} {flip}: {}", e.message));
            assert_eq!(resolved(&snapshot, id)["flip"], flip, "{id}");
        }
    }
    let repeats = [
        (
            json!({"type":"linear","count":3,"offset":[{"tokenId":"step"},-4.5]}),
            json!({"type":"linear","count":3,"offset":[12,-4.5]}),
        ),
        (
            json!({"type":"radial","count":12}),
            json!({"type":"radial","count":12}),
        ),
        (
            json!({"type":"radial","count":2,"center":[0.5,3],"angle":{"tokenId":"tilt"}}),
            json!({"type":"radial","count":2,"center":[0.5,3],"angle":-30}),
        ),
        (json!("none"), json!("none")),
    ];
    for id in ["frame", "group", "use"] {
        for (written, literal) in &repeats {
            let snapshot = commit(&[merge(id, json!({"repeat":written}))]);
            let snapshot = snapshot.unwrap_or_else(|e| panic!("{id} {written}: {}", e.message));
            assert_eq!(&resolved(&snapshot, id)["repeat"], literal, "{id}");
        }
    }
}

#[test]
fn a_mistake_says_what_to_write() {
    let linear = |more: Value| {
        let mut own = json!({"type":"linear","count":3,"offset":[1,1]});
        let more = more.as_object().unwrap().clone();
        own.as_object_mut().unwrap().extend(more);
        json!({"repeat":own})
    };
    for (props, field, says) in [
        (json!({"rotate":"45deg"}), "rotate", "number of degrees"),
        (json!({"rotate":361}), "rotate", "-360..360"),
        (json!({"rotate":{"tokenId":"step"}}), "tokenId", "type"),
        (json!({"flip":true}), "flip", "\"x\" (left and right"),
        (json!({"flip":"horizontal"}), "flip", "Did you mean 'x'?"),
        (json!({"flip":"Vertical"}), "flip", "Did you mean 'y'?"),
        (json!({"repeat":3}), "repeat", "type:\"linear\""),
        (json!({"repeat":{"count":3}}), "repeat.type", "radial"),
        (linear(json!({"gap":3})), "repeat.gap", "count, offset"),
        (linear(json!({"count":1})), "repeat.count", "2..100"),
        (linear(json!({"count":101})), "repeat.count", "2..100"),
        (linear(json!({"count":2.5})), "repeat.count", "whole number"),
        (linear(json!({"offset":[1]})), "repeat.offset", "[x, y]"),
        (
            linear(json!({"offset":[1,20000]})),
            "repeat.offset",
            "10000",
        ),
        (
            json!({"repeat":{"type":"radial","count":4,"center":["50%",0]}}),
            "repeat.center",
            "parts of the box",
        ),
        (
            json!({"repeat":{"type":"radial","count":4,"angle":400}}),
            "repeat.angle",
            "go around once",
        ),
        (
            json!({"states":{"hover":{"rotate":4}}}),
            "props.states.hover.rotate",
            "Unsupported",
        ),
    ] {
        let (at, message) = refused(&[merge("group", props.clone())]);
        assert_eq!(at, field, "{props}: {message}");
        assert!(message.contains(says), "{props}: {message}");
    }
    let repeat = json!({"repeat":{"type":"radial","count":4}});
    for id in ["box", "photo", "words", "star", "sign", "home"] {
        let (field, message) = refused(&[merge(id, repeat.clone())]);
        assert_eq!(field, "props.repeat", "{id}: {message}");
    }
    for (key, meant) in [
        ("rotation", "rotate"),
        ("scaleX", "flip"),
        ("mirror", "flip"),
        ("copies", "repeat"),
    ] {
        let error = commit(&[merge("group", json!({key:4}))]).unwrap_err();
        assert_eq!(error.node.unwrap().suggestion.as_deref(), Some(meant));
    }
}

/// Some writers have no whole numbers, only `3.0`.
#[test]
fn a_count_with_a_point_is_a_whole_number_in_a_scene() {
    for repeat in [
        json!({"type":"linear","count":3.0,"offset":[10,0]}),
        json!({"type":"radial","count":3.0}),
    ] {
        let mut snapshot = commit(&[merge("group", json!({ "repeat": repeat }))]).unwrap();
        // Nothing here to measure texts with.
        snapshot.nodes.retain(|n| n.id != "words");
        let scene = scene(&snapshot, "screen");
        let nodes = scene["nodes"].as_array().unwrap();
        let group = nodes.iter().find(|n| n["id"] == "group").unwrap();
        assert_eq!(group["repeat"]["count"].as_u64(), Some(3), "{repeat}");
    }
    for count in [2.5, 1.0, 101.0, -3.0, 1e30] {
        let repeat = json!({"repeat":{"type":"radial","count":count}});
        assert_eq!(refused(&[merge("group", repeat)]).0, "repeat.count");
    }
}

/// Neither when it is written nor when a turned layer is moved there; and the page itself has none.
#[test]
fn a_frame_on_a_page_is_not_turned() {
    let linear = json!({"type":"linear","count":2,"offset":[1,1]});
    for (props, key) in [
        (json!({"rotate":10}), "rotate"),
        (json!({"flip":"y"}), "flip"),
        (json!({"repeat":linear}), "repeat"),
    ] {
        for id in ["screen", "card"] {
            let (field, message) = refused(&[merge(id, props.clone())]);
            assert_eq!(field, key, "{id}: {message}");
            assert!(message.contains("a layer in it"), "{message}");
        }
        assert!(refused(&[merge("home", props)]).0.starts_with("props."));
    }
    let nothing = json!({"rotate":0,"flip":"none","repeat":"none"});
    commit(&[merge("screen", nothing)]).unwrap();
    let out = Operation::ReparentNode {
        id: "frame".into(),
        parent_id: "home".into(),
        index: None,
    };
    commit(std::slice::from_ref(&out)).unwrap();
    let (field, _) = refused(&[merge("frame", json!({"rotate":10})), out]);
    assert_eq!(field, "rotate");
}

#[test]
fn overrides_and_merge_writes_replace_a_turn_and_take_it_away() {
    let with = |overrides: Value| commit(&[merge("use", json!({"overrides":overrides}))]).unwrap();
    let master = with(json!({}));
    let dot = resolved(&master, "use/dot");
    assert_eq!((&dot["rotate"], &dot["flip"]), (&json!(45), &json!("x")));
    let radial = json!({"type":"radial","count":5});
    let other = with(json!({"dot":{"rotate":{"tokenId":"tilt"},"flip":"none"},
        "row":{"repeat":radial}}));
    let dot = resolved(&other, "use/dot");
    assert_eq!(
        (&dot["rotate"], &dot["flip"]),
        (&json!(-30), &json!("none"))
    );
    // A repeat is a value: it is not mixed with the one that was there.
    assert_eq!(resolved(&other, "use/row")["repeat"], radial);
    let none = with(json!({"row":{"repeat":"none"}}));
    assert_eq!(resolved(&none, "use/row")["repeat"], "none");
    let ops = [
        merge("group", json!({"repeat":radial,"rotate":3})),
        merge("group", json!({"repeat":null,"rotate":null})),
    ];
    let group = resolved(&commit(&ops).unwrap(), "group");
    assert!(group.get("repeat").is_none() && group.get("rotate").is_none());
}

/// Every node that is painted again counts, times all the repeats around it, in instances too.
#[test]
fn copies_have_a_limit_for_a_root_frame() {
    let linear = |count: usize| json!({"repeat":{"type":"linear","count":count,"offset":[1,1]}});
    // The group with as many boxes in it.
    let filled = |count: usize, boxes: usize| {
        let size = json!({"width":10,"height":10});
        let own = |i| create(&format!("b{i}"), NodeKind::Rectangle, "group", size.clone());
        let mut ops: Vec<Operation> = (0..boxes).map(own).collect();
        ops.push(merge("group", linear(count)));
        ops
    };
    commit(&filled(100, 19)).unwrap();
    // 99 · 21 of the group, and 2 · 2 of the row in the instance.
    let (field, message) = refused(&filled(100, 20));
    assert_eq!(field, "repeat");
    assert!(
        message.contains("paint 2083 nodes more") && message.contains("2000 are the most"),
        "{message}"
    );
    let nested = |outer: usize, inner: usize| {
        let mut ops = vec![create(
            "inner",
            NodeKind::Group,
            "group",
            json!({"width":10,"height":10}),
        )];
        let size = json!({"width":10,"height":10});
        ops.push(create("b", NodeKind::Rectangle, "inner", size));
        ops.push(merge("inner", linear(inner)));
        ops.push(merge("group", linear(outer)));
        ops
    };
    commit(&nested(20, 49)).unwrap();
    let (_, message) = refused(&nested(20, 51));
    // 19 + 2 · (20 · 51 - 1) + 4.
    assert!(message.contains("paint 2061 nodes more"), "{message}");
    let (_, message) = refused(&[
        merge("use", linear(100)),
        merge("use", json!({"overrides":{"row":linear(10)}})),
    ]);
    // 99 of the instance and of its dot, 999 of the row and of the one in it.
    assert!(message.contains("paint 2196 nodes more"), "{message}");
}

/// What is behind a copy is something else for each.
#[test]
fn what_shows_its_backdrop_is_not_repeated() {
    let glass = json!([{"type":"backdrop-blur","radius":4}]);
    let two = json!({"type":"linear","count":2,"offset":[1,1]});
    let into = |id: &str| create(id, NodeKind::Frame, "group", json!({"effects":glass}));
    let ops = [into("bar"), merge("group", json!({"repeat":two}))];
    let (field, message) = refused(&ops);
    assert_eq!(field, "repeat");
    assert!(message.contains("`bar` in it shows what is behind it"));
    let ops = [merge("group", json!({"repeat":two,"effects":glass}))];
    assert!(refused(&ops).1.starts_with("it shows what is behind it"));
    let pane = json!([{"type":"glass"}]);
    let ops = [merge("group", json!({"repeat":two,"effects":pane}))];
    assert!(refused(&ops).1.starts_with("it shows what is behind it"));
    // Also when only a state or an instance has it.
    let hover = json!({"states":{"hover":{"effects":glass}}});
    let ops = [
        create("bar", NodeKind::Frame, "group", hover),
        merge("group", json!({"repeat":two})),
    ];
    assert!(refused(&ops).1.contains("backdrop effect"));
    let ops = [merge("use", json!({"overrides":{"one":{"effects":glass}}}))];
    assert!(refused(&ops).1.contains("`use/one` in it"));
    // A blur of the layer itself is the same in every copy.
    let blur = json!({"repeat":two,"effects":[{"type":"blur","radius":4}]});
    commit(&[merge("group", blur)]).unwrap();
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
/// well. A turned node is laid out like an upright one.
#[test]
fn a_scene_has_it_only_where_it_does_something_and_layout_does_not_change() {
    let find = |scene: &Value, id: &str| {
        let nodes = scene["nodes"].as_array().unwrap();
        nodes.iter().find(|n| n["id"] == id).unwrap().clone()
    };
    let with = |ops: &[Operation]| {
        let stack = json!({"mode":"row","gap":4});
        let hug = json!({"layout":stack,"width":"hug","height":"hug"});
        let ops = [&[merge("frame", hug)], ops].concat();
        let mut snapshot = commit(&ops).unwrap();
        // Nothing here to measure texts with.
        snapshot.nodes.retain(|n| n.id != "words");
        snapshot.nodes.iter_mut().for_each(|n| {
            if n.id == "box" || n.id == "group" {
                n.parent_id = Some("frame".into());
            }
        });
        snapshot
    };
    let plain = scene(&with(&[]), "screen");
    let text = plain.to_string();
    assert_eq!(
        ["rotate", "flip", "repeat"].map(|key| text.matches(&format!("\"{key}\"")).count()),
        [1, 1, 1],
        "in the component"
    );
    let nothing = json!({"rotate":0,"flip":"none"});
    let ops = ["box", "star", "frame", "photo"].map(|id| merge(id, nothing.clone()));
    let same = scene(&with(&ops), "screen");
    assert_eq!(same["nodes"], plain["nodes"]);
    let key = |scene: &Value| scene["provenance"]["sourceSceneKey"].clone();
    assert_eq!(key(&same), key(&plain));
    // All the way around is where it was.
    let around = scene(&with(&[merge("box", json!({"rotate":-360}))]), "screen");
    assert_eq!(around["nodes"], plain["nodes"]);

    let two = json!({"type":"radial","count":2,"angle":30.0});
    let look = json!({"rotate":-37.5,"flip":"xy"});
    let ops = [
        merge("box", look.clone()),
        merge("frame", look),
        merge("group", json!({"repeat":two})),
    ];
    let snapshot = with(&ops);
    let turned = scene(&snapshot, "screen");
    assert_ne!(key(&turned), key(&plain));
    let own = find(&turned, "box");
    assert_eq!(
        (&own["rotate"], &own["flip"]),
        (&json!(-37.5), &json!("xy"))
    );
    assert_eq!(find(&turned, "group")["repeat"], two);
    // Bounds, those of what hugs it and of what is beside it.
    let all = plain["nodes"].as_array().unwrap().iter();
    for (before, after) in all.zip(turned["nodes"].as_array().unwrap()) {
        assert_eq!(before["bounds"], after["bounds"], "{}", before["id"]);
    }

    // Drawn by itself it is upright.
    let alone = scene(&snapshot, "frame");
    let alone = find(&alone, "frame");
    assert!(alone.get("rotate").is_none() && alone.get("flip").is_none());
}
