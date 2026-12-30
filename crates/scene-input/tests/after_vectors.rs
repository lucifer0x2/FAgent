//! `textPath` on a text (Task 65): what it takes, what it excludes, and what a merge write makes of it.
#[allow(dead_code)]
mod fixture_support;
use fagent_scene_input::{validate::Candidate, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

const DISC: &str = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z";

/// The frame `bar` with the text `motto` along an arc.
fn project() -> Snapshot {
    let mut snapshot = fixture(0, 0);
    let sized = json!({"width":390,"height":200});
    snapshot.nodes.extend([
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

#[test]
fn every_form_is_taken_as_written() {
    for path in [
        json!({"path":"M0 0h10"}),
        json!({"path":"M0 50A50 50 0 0 1 100 50","viewBox":[100, 50],"start":0.25}),
        json!({"path":"M0 0h10","viewBox":[-5, -5, 20, 20],"start":0}),
    ] {
        let props = text(
            json!({"textPath":path,"textAlign":"center","width":"fill","letterSpacing":1,
            "textDecoration":"none","fontFeatures":{"liga":0}}),
        );
        assert_eq!(
            resolved(create(NodeKind::Text, props), "it")["textPath"],
            path
        );
    }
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
    assert!(after(create(
        NodeKind::Vector,
        json!({"path":DISC,"textPath":{"path":"M0 0h9"}})
    ))
    .is_err());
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
