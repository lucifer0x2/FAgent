//! `op` on the entries of a path, `taper` on a vector's stroke and `textPath` on a text (Task 65, P9):
//! what each takes, what it excludes, and what instances, states and merge writes make of it.
#[allow(dead_code)]
mod fixture_support;
use fagent_scene_input::{
    validate::{
        delta::{facts, validate_batch, Batch},
        Candidate,
    },
    *,
};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

const DISC: &str = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z";
const DOT: &str = "M8 8h8v8h-8z";

/// The masters `ring` (a disc without a square), `edge` (a tapered line) and `badge` (a frame with the
/// text `motto` along an arc), and the frame `bar`.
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
        node("motto", NodeKind::Text, Some("bar"), text(json!({}))),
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

fn text(more: Value) -> Value {
    let base = json!({"text":"Round and round","fontId":"font","fontSize":16,"lineHeight":24,
        "width":200,"height":100,"textPath":{"path":"M0 80Q100 0 200 80"}});
    with(base, more)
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

fn merge(id: &str, props: Value) -> Operation {
    let mut write = update(id, props);
    if let Operation::UpdateNode { merge, .. } = &mut write {
        *merge = true;
    }
    write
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
            "fill":[sweep, {"type":"solid","color":"#fff","blendMode":"multiply"}]}),
        json!({"path":[{"d":DISC,"op":"union"},{"d":DOT,"op":"intersect"},{"d":DOT}],
            "shadow":[{"y":2,"blur":4,"color":"#0008"}],"states":{"hover":{"fill":"#f00"}}}),
        json!({"path":DISC,"stroke":{"color":sweep,"width":3,"taper":[0, 1],"cap":"butt","join":"miter"}}),
        json!({"path":[{"d":DISC,"stroke":{"taper":[1, 1],"dash":[2, 1]}},{"d":DOT}],
            "stroke":{"color":"#000","taper":[0.5, 0.25]}}),
    ] {
        let kept = resolved(vector(props.clone()), "it");
        for (key, value) in props.as_object().unwrap() {
            assert_eq!(&kept[key], value);
        }
    }
    for path in [
        json!({"path":"M0 0h10"}),
        json!({"path":"M0 50A50 50 0 0 1 100 50","viewBox":[100, 50],"start":0.25}),
        json!({"path":"M0 0h10","viewBox":[-5, -5, 20, 20],"start":0}),
    ] {
        let props = text(
            json!({"textPath":path,"textAlign":"center","width":"fill","letterSpacing":1,
            "textDecoration":"none","fontFeatures":{"liga":0},"stroke":{"color":"#fff"}}),
        );
        assert_eq!(
            resolved(create(NodeKind::Text, props), "it")["textPath"],
            path
        );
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

#[test]
fn a_text_path_needs_a_box_and_one_line() {
    let it = |more: Value| create(NodeKind::Text, text(more));
    let path = |path: Value| it(json!({"textPath":path}));
    assert_refused(
        path(json!("M0 0h9")),
        "textPath",
        "an object {path, viewBox?, start?}",
    );
    assert_refused(path(json!({"start":0})), "textPath.path", "requires path");
    assert_refused(
        path(json!({"path":"M0 0h9","side":"left"})),
        "textPath.side",
        "path, viewBox and start",
    );
    assert_refused(
        path(json!({"path":"M0 0h9#"})),
        "textPath.path",
        "invalid at character 7",
    );
    assert_refused(
        path(json!({"path":"M4 4z"})),
        "textPath.path",
        "needs a length",
    );
    assert_refused(
        path(json!({"path":"M0 0h9","viewBox":[0, 9]})),
        "textPath.viewBox",
        "viewBox takes",
    );
    assert_refused(
        path(json!({"path":"M0 0h9","start":-0.1})),
        "textPath.start",
        "0 to 1",
    );
    assert_refused(
        path(json!({"path":"M0 0h100","viewBox":[1e-37, 1e-37]})),
        "textPath.path",
        "a million times as large as its viewBox",
    );
    let long = format!("M0 0{}", "h1".repeat(1100));
    assert_refused(path(json!({"path":long})), "textPath.path", "it takes 2048");
    assert_refused(it(json!({"width":"hug"})), "width", "nothing to hug");
    assert_refused(it(json!({"height":null})), "height", "nothing to hug");
    let narrow = json!([{"maxWidth":390,"props":{"width":"hug"}}]);
    assert_refused(
        it(json!({"responsive":narrow})),
        "props.responsive[0].props.width",
        "nothing to hug",
    );
    for text in ["a\nb", "a\rb", "a\r\nb"] {
        assert_refused(it(json!({"text":text})), "text", "one line");
    }
    assert_refused(it(json!({"maxLines":2})), "maxLines", "one line");
    assert_refused(
        it(json!({"textDecoration":"underline"})),
        "textDecoration",
        "as a vector",
    );
    let look = json!({"textDecoration":{"line":"underline","style":"wavy"}});
    assert_refused(it(look), "textDecoration", "as a vector");
    // Only texts have one.
    assert!(after(vector(json!({"path":DISC,"textPath":{"path":"M0 0h9"}}))).is_err());
}

#[test]
fn a_merge_write_changes_a_text_path_by_key() {
    let props = resolved(merge("motto", json!({"textPath":{"start":0.5}})), "motto");
    assert_eq!(
        props["textPath"],
        json!({"path":"M0 80Q100 0 200 80","start":0.5})
    );
    let props = resolved(merge("motto", json!({"textPath":null})), "motto");
    assert!(props.get("textPath").is_none());
}

#[test]
fn a_text_along_a_path_is_not_looked_for_in_its_box() {
    let line = json!({"text":"Round","x":0,"y":20,"width":400});
    let node = |id: &str, more: Value| {
        let bounds = json!({"x":0,"y":0,"width":200,"height":100});
        with(
            json!({"id":id,"kind":"text","bounds":bounds,"fontSize":16,"lines":[line]}),
            more,
        )
    };
    let mut scene =
        json!({"nodes":[node("a", json!({})), node("b", json!({"textPath":{}}))],"diagnostics":[]});
    scene_diagnostics::append(&mut scene, &[]);
    let found = scene["diagnostics"].as_array().unwrap();
    let ids: Vec<_> = found
        .iter()
        .filter_map(|issue| issue.get("nodeId"))
        .collect();
    assert_eq!(ids, ["a"]);
    // And Canvas2D, which draws it straight, says so.
    scene["diagnostics"] = json!([]);
    scene_diagnostics::report_canvas(&mut scene);
    assert_eq!(scene["diagnostics"][0]["property"], "textPath");
    assert_eq!(scene["diagnostics"][0]["nodeIds"], json!(["b"]));
}

/// An entry changes the stroke of a state as it does the one at rest.
#[test]
fn a_state_and_an_entry_may_not_make_a_tapered_dash_together() {
    let line = |entry: Value, resting: Value, state: Value| {
        let mut props = json!({"path":[{"d":"M2 4h20"},{"d":"M2 12h20","stroke":entry}],
            "states":{"focus":{"opacity":1},"hover":{"stroke":state}}});
        if resting != Value::Null {
            props["stroke"] = resting;
        }
        vector(props)
    };
    let (ink, dash, taper) = (
        json!({"color":"#111"}),
        json!({"dash":[2, 2]}),
        json!({"taper":[1, 0]}),
    );
    let inked = |stroke: &Value| with(ink.clone(), stroke.clone());
    for (entry, resting, state) in [
        (dash.clone(), ink.clone(), taper.clone()),
        (taper.clone(), ink.clone(), dash.clone()),
        // Without one at rest that of the state is what the entry changes.
        (inked(&dash), Value::Null, inked(&taper)),
    ] {
        let (own, message) = refused(line(entry, resting, state));
        assert_eq!(own, "props.states.hover.stroke.taper", "{message}");
        assert!(message.contains("leave one of them out"), "{message}");
        assert!(message.contains("path[1]"), "{message}");
    }
    // One that has neither, or takes back the other, may be in both.
    let even = json!({"dash":[2, 2],"taper":[1, 1]});
    let solid = json!({"dash":[],"taper":[1, 0]});
    for (entry, state) in [
        (json!("none"), &taper),
        (json!({"width":3}), &dash),
        (even, &taper),
        (solid, &dash),
    ] {
        after(line(entry, ink.clone(), state.clone())).unwrap();
    }
}

/// A scene has them as `f32`.
#[test]
fn a_taper_that_a_scene_cannot_tell_from_0_is_none() {
    let line = |taper: Value| {
        let stroke = json!({"color":"#111","taper":taper});
        vector(json!({"path":"M2 12h20","stroke":stroke}))
    };
    for taper in [json!([1e-50, 0]), json!([0, 1e-50]), json!([1e-50, 1e-50])] {
        assert_refused(line(taper), "props.stroke.taper", "not both 0");
    }
    after(line(json!([1e-40, 0]))).unwrap();
    // Nor one that it cannot tell from 1.
    let stroke = json!({"color":"#111","taper":[1, 0.999999999999],"dash":[2, 2]});
    after(vector(json!({"path":"M2 12h20","stroke":stroke}))).unwrap();
}

/// What a component gets may be too much for its instances, for a batch as for the whole project.
#[test]
fn a_component_does_not_break_its_instances() {
    let used = |id: &str, props: Value| Operation::CreateNode {
        id: "it".into(),
        kind: NodeKind::Instance,
        parent_id: Some("bar".into()),
        props: with(json!({ "componentId": id }), props),
        index: None,
    };
    let dashed = json!({"stroke":{"dash":[2, 2],"taper":[1, 1]}});
    let tapered = json!({"path":[{"d":"M2 12h20","stroke":{"taper":[1, 0]}}]});
    let stroked = json!({"path":DISC,"component":{"name":"ring"},"stroke":{"color":"#111"}});
    let hovered = json!({"states":{"hover":{"stroke":{"color":"#111","width":3}}}});
    let joined = json!({"path":[{"d":DISC},{"d":DOT,"op":"exclude"}],"stroke":null});
    for (icon, first, instance, change) in [
        ("edge", json!({}), dashed, tapered),
        ("ring", stroked, hovered, joined),
    ] {
        let mut before = Candidate::from_snapshot(&project());
        let mut changed = BTreeSet::new();
        let update = |props: Value, merge: bool| Operation::UpdateNode {
            id: icon.into(),
            props,
            merge,
        };
        if first != json!({}) {
            before.apply(&update(first, false), &mut changed).unwrap();
        }
        before.apply(&used(icon, instance), &mut changed).unwrap();
        before.validate().unwrap();
        let mut after = before.clone();
        after.apply(&update(change, true), &mut changed).unwrap();
        let whole = after.validate().unwrap_err();
        let batch = Batch {
            nodes: &[icon.into()],
            deleted: &[],
            notes: &[],
            tokens: &[],
            styles: &[],
            max_nodes: MAX_NODES,
        };
        let known = facts(&before, ["it", "nested"].into_iter());
        let part = validate_batch(&before, &after, &batch, &known);
        let part = part.map(drop).unwrap_err();
        assert_eq!((&part.field, &part.message), (&whole.field, &whole.message));
        assert!(whole.field.unwrap().contains("stroke"), "{}", whole.message);
    }
}
