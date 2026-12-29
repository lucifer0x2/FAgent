//! `op` on the entries of a path and `taper` on a vector's stroke (Task 65): what each takes, what it
//! excludes, and what instances and states make of it.
#[allow(dead_code)]
mod fixture_support;
use fagent_scene_input::{validate::Candidate, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

const DISC: &str = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z";
const DOT: &str = "M8 8h8v8h-8z";

/// The masters `ring` (a disc without a square) and `edge` (a tapered line), and the frame `bar`.
fn project() -> Snapshot {
    let mut snapshot = fixture(0, 0);
    let ring = json!({"component":{"name":"ring"},"fill":"#111111",
        "path":[{"d":DISC},{"d":DOT,"op":"subtract"}]});
    let edge = json!({"component":{"name":"edge"},"path":"M2 12h20",
        "stroke":{"color":"#111111","width":2,"taper":[1,0]}});
    let sized = json!({"width":390,"height":200});
    snapshot.nodes.extend([
        node("icons", NodeKind::Frame, Some("library"), sized.clone()),
        node("ring", NodeKind::Vector, Some("icons"), ring),
        node("edge", NodeKind::Vector, Some("icons"), edge),
        node("home", NodeKind::Page, None, json!({})),
        node("bar", NodeKind::Frame, Some("home"), sized),
    ]);
    snapshot
}

fn with(base: Value, more: Value) -> Value {
    let mut all = base;
    let props = all.as_object_mut().unwrap();
    props.extend(more.as_object().unwrap().clone());
    props.retain(|_, value| !value.is_null());
    all
}

fn create(kind: NodeKind, props: Value) -> Operation {
    Operation::CreateNode {
        id: "it".into(),
        kind,
        parent_id: Some("bar".into()),
        props,
        index: None,
    }
}

fn after(op: Operation) -> Result<Snapshot> {
    let mut snapshot = project();
    let mut candidate = Candidate::from_snapshot(&snapshot);
    candidate.apply(&op, &mut BTreeSet::new())?;
    candidate.validate()?;
    snapshot.nodes = candidate.nodes.into_values().collect();
    Ok(snapshot)
}

fn resolved(op: Operation, id: &str) -> Value {
    let snapshot = after(op).unwrap();
    let nodes = resolved_expanded_nodes(&snapshot, "default").unwrap();
    nodes.into_iter().find(|n| n.id == id).unwrap().props
}

/// The field and the message of what `op` is refused with.
fn refused(op: Operation) -> (String, String) {
    let Err(error) = after(op) else {
        panic!("it is taken");
    };
    (error.field.unwrap_or_default(), error.message)
}

fn assert_refused(op: Operation, field: &str, words: &str) {
    let (own, message) = refused(op);
    assert_eq!(own, field, "{message}");
    assert!(message.contains(words), "{message}");
}

fn vector(props: Value) -> Operation {
    create(NodeKind::Vector, props)
}

#[test]
fn every_form_is_taken_as_written() {
    let sweep = json!({"type":"linear","stops":[[0,"#000"],[1,"#fff"]]});
    for props in [
        json!({"path":[{"d":DISC},{"d":DOT,"op":"union"},{"d":DOT,"op":"exclude","fillRule":"evenodd"}],
            "fill":sweep}),
        json!({"path":[{"d":DISC,"op":"union"},{"d":DOT,"op":"intersect"},{"d":DOT}],
            "states":{"hover":{"fill":"#f00"}}}),
        json!({"path":DISC,"stroke":{"color":"#000","width":3,"taper":[0, 1],"cap":"butt","join":"miter"}}),
        json!({"path":[{"d":DISC,"stroke":{"taper":[1, 1],"dash":[2, 1]}},{"d":DOT}],
            "stroke":{"color":"#000","taper":[0.5, 0.25]}}),
    ] {
        let kept = resolved(vector(props.clone()), "it");
        for (key, value) in props.as_object().unwrap() {
            assert_eq!(&kept[key], value);
        }
    }
}

#[test]
fn a_shape_made_by_op_is_painted_as_one() {
    let two = |first: Value, second: Value| {
        json!([
            with(json!({"d":DISC}), first),
            with(json!({"d":DOT}), second)
        ])
    };
    let path = |first: Value, second: Value| vector(json!({"path":two(first, second)}));
    let cut = json!({"op":"subtract"});
    assert_refused(
        path(json!({}), json!({"op":"minus"})),
        "props.path[1].op",
        "union, subtract, intersect, exclude",
    );
    assert_refused(
        path(cut.clone(), json!({})),
        "props.path[0].op",
        "nothing before the first entry",
    );
    for own in [
        json!({"fill":"#f00"}),
        json!({"opacity":0.5}),
        json!({"stroke":"none"}),
    ] {
        let key = own.as_object().unwrap().keys().next().unwrap().clone();
        let both = with(own.clone(), cut.clone());
        assert_refused(
            path(own, cut.clone()),
            &format!("props.path[0].{key}"),
            "second vector",
        );
        assert_refused(
            path(json!({}), both),
            &format!("props.path[1].{key}"),
            "own fill paints",
        );
    }
    let stroke = json!({"color":"#111"});
    let shape = two(json!({}), cut);
    let words = "Write its outline as one path without op";
    assert_refused(
        vector(json!({"path":shape,"stroke":stroke})),
        "props.stroke",
        words,
    );
    let states = json!({"hover":{"stroke":stroke}});
    assert_refused(
        vector(json!({"path":shape,"states":states})),
        "props.states.hover.stroke",
        words,
    );
    // Where an instance or an override gives it one as well.
    let used = json!({"componentId":"ring","stroke":stroke});
    assert_refused(create(NodeKind::Instance, used), "props.stroke", words);
    let used = json!({"componentId":"ring","fill":"#f00"});
    assert_eq!(
        resolved(create(NodeKind::Instance, used), "it")["fill"],
        "#f00"
    );
}

#[test]
fn a_taper_has_two_shares_and_no_dash() {
    let line = |stroke: Value| {
        let stroke = with(json!({"color":"#111"}), stroke);
        vector(json!({"path":"M2 12h20","stroke":stroke}))
    };
    for wrong in [
        json!(0.5),
        json!([1]),
        json!([1, 0, 1]),
        json!([0, 0]),
        json!([0, 2]),
        json!(["a", 1]),
    ] {
        assert_refused(
            line(json!({"taper":wrong})),
            "props.stroke.taper",
            "[start, end]",
        );
    }
    let words = "leave one of them out";
    assert_refused(
        line(json!({"taper":[1, 0],"dash":[2, 2]})),
        "props.stroke.taper",
        words,
    );
    let entry = json!([{"d":"M2 12h20","stroke":{"dash":[2, 2]}}]);
    let stroke = json!({"color":"#111","taper":[1, 0]});
    assert_refused(
        vector(json!({"path":entry,"stroke":stroke})),
        "props.path[0].stroke.taper",
        words,
    );
    // An instance and a state take the rest from the stroke at rest.
    let used = |more: Value| {
        create(
            NodeKind::Instance,
            with(json!({"componentId":"edge"}), more),
        )
    };
    assert_refused(
        used(json!({"stroke":{"dash":[2, 2]}})),
        "props.stroke.taper",
        words,
    );
    let states = json!({"hover":{"stroke":{"dash":[2, 2]}}});
    assert_refused(
        used(json!({"states":states})),
        "props.states.hover.stroke.taper",
        words,
    );
    let even = resolved(used(json!({"stroke":{"dash":[2, 2],"taper":[1, 1]}})), "it");
    assert_eq!(even["stroke"]["dash"], json!([2, 2]));
    let red = resolved(used(json!({"stroke":{"color":"#f00"}})), "it");
    assert_eq!(
        red["stroke"],
        json!({"color":"#f00","width":2,"taper":[1, 0]})
    );
    // A box has a width for each side instead.
    let boxed = json!({"stroke":{"color":"#111","taper":[1, 0]}});
    assert!(after(create(NodeKind::Rectangle, boxed)).is_err());
}
