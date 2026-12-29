//! Long dash patterns, their caps and where they begin, on boxes and vectors (Task 65): what each
//! takes, states, instances and merge writes.
#[allow(dead_code)]
mod fixture_support;
use fagent_scene_input::{validate::Candidate, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

const CHECK: &str = "M20 6 9 17l-5-5";

/// The icon `check` in the frame `icons`, and the frame `bar`.
fn project() -> Snapshot {
    let mut snapshot = fixture(0, 0);
    let icon = json!({"component":{"name":"check"},"path":CHECK,
        "stroke":{"color":"#111111","width":2,"dash":[4,2,1,2],"dashOffset":1}});
    let bar = json!({"width":390,"height":56});
    snapshot.nodes.extend([
        node(
            "icons",
            NodeKind::Frame,
            Some("library"),
            json!({"width":390,"height":56}),
        ),
        node("check", NodeKind::Vector, Some("icons"), icon),
        node("home", NodeKind::Page, None, json!({})),
        node("bar", NodeKind::Frame, Some("home"), bar),
    ]);
    snapshot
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

fn icon(look: &Value) -> Operation {
    let mut props = json!({ "path": CHECK });
    let look = look.as_object().unwrap().clone();
    props.as_object_mut().unwrap().extend(look);
    create(NodeKind::Vector, props)
}

fn boxed(look: &Value) -> Operation {
    create(NodeKind::Rectangle, look.clone())
}

fn used(look: &Value) -> Operation {
    let mut props = look.clone();
    props["componentId"] = json!("check");
    create(NodeKind::Instance, props)
}

fn after(ops: &[Operation]) -> Result<Snapshot> {
    let mut snapshot = project();
    let mut candidate = Candidate::from_snapshot(&snapshot);
    for op in ops {
        candidate.apply(op, &mut BTreeSet::new())?;
    }
    candidate.validate()?;
    snapshot.nodes = candidate.nodes.into_values().collect();
    Ok(snapshot)
}

/// The props of `it`, resolved.
fn resolved(ops: &[Operation]) -> Value {
    let snapshot = after(ops).unwrap_or_else(|e| panic!("{ops:?}: {e:?}"));
    let nodes = resolved_expanded_nodes(&snapshot, "default").unwrap();
    nodes.into_iter().find(|n| n.id == "it").unwrap().props
}

#[test]
fn strokes_are_taken_as_written() {
    for look in [
        json!({"stroke":{"color":"#000","dash":[4,2],"dashOffset":-1.5,"cap":"round"}}),
        json!({"stroke":{"color":"#000","dash":[6,2,1,2,1,2,1,3],"cap":"square"}}),
        // A state or an override may take the dash away and leave the rest.
        json!({"stroke":{"color":"#000","dash":[],"dashOffset":3,"cap":"butt"}}),
    ] {
        for op in [boxed(&look), icon(&look)] {
            assert_eq!(resolved(&[op])["stroke"], look["stroke"]);
        }
    }
    let list = json!({"stroke":[{"color":"#000"},{"color":"#fff","dash":[4,2,1,2],"cap":"round"}]});
    assert_eq!(resolved(&[boxed(&list)])["stroke"], list["stroke"]);
    for look in [
        json!({"stroke":{"color":"#000","width":2,"join":"miter","miterLimit":10}}),
        json!({"stroke":{"color":"#000"},"path":[{"d":CHECK},
            {"d":CHECK,"stroke":{"color":"#f00","dash":[4,2,1,2]}},{"d":CHECK,"stroke":{"miterLimit":3}}]}),
    ] {
        let props = resolved(&[icon(&look)]);
        for (key, value) in look.as_object().unwrap() {
            assert_eq!(&props[key], value);
        }
    }
}

#[test]
fn mistakes_name_their_place() {
    let stroke = |more: Value| {
        let mut stroke = json!({"color":"#000"});
        let more = more.as_object().unwrap().clone();
        stroke.as_object_mut().unwrap().extend(more);
        json!({ "stroke": stroke })
    };
    let icons = [
        (
            stroke(json!({"dash":[4,2,1]})),
            "stroke.dash",
            "4 such pairs",
        ),
        (
            stroke(json!({"miterLimit":0})),
            "stroke.miterLimit",
            "1..100",
        ),
        (
            stroke(json!({"dashOffset":[1]})),
            "stroke.dashOffset",
            "in viewBox units",
        ),
    ];
    for (look, field, says) in icons {
        for state in [false, true] {
            let (look, prefix) = match state {
                true => (json!({"states":{"hover":look}}), "props.states.hover."),
                false => (look.clone(), ""),
            };
            let error = after(&[icon(&look)]).unwrap_err();
            let at = error.field.unwrap_or_default();
            // At rest a stroke of a vector is named from `props` on.
            let named = at == format!("{prefix}{field}") || at == format!("props.{field}");
            assert!(named, "{look}: {at}");
            assert!(error.message.contains(says), "{look}: {}", error.message);
        }
    }
    for (look, field, says) in [
        (
            stroke(json!({"dash":[4,2,0,2]})),
            "stroke.dash",
            "greater than 0",
        ),
        (
            stroke(json!({"dash":[1,1,1,1,1,1,1,1,1,1]})),
            "stroke.dash",
            "up to 4",
        ),
        (
            stroke(json!({"cap":"flat"})),
            "stroke.cap",
            "butt, round, square",
        ),
        (
            stroke(json!({"dashOffset":"2"})),
            "stroke.dashOffset",
            "in px",
        ),
        (
            stroke(json!({"miterLimit":4})),
            "stroke.miterLimit",
            "its radius",
        ),
        (stroke(json!({"join":"round"})), "stroke.join", "its radius"),
        (
            json!({"stroke":[{"color":"#000"},{"color":"#000","cap":1}]}),
            "stroke[1].cap",
            "butt",
        ),
        (
            json!({"stroke":{"color":"#000","width":[1,2],"dash":[4,2,1,2]}}),
            "stroke.dash",
            "one width",
        ),
    ] {
        let error = after(&[boxed(&look)]).unwrap_err();
        assert_eq!(error.field.as_deref(), Some(field), "{look}: {error:?}");
        assert!(error.message.contains(says), "{look}: {}", error.message);
    }
}

/// AC: an icon as a component, whose stroke an instance changes.
#[test]
fn an_instance_changes_the_stroke_of_its_icon() {
    let own = json!({"stroke":{"color":"#00f"},
        "states":{"hover":{"stroke":{"color":"#ff0000"}}}});
    let props = resolved(&[used(&own)]);
    let of = |color: &str| json!({"color":color,"width":2,"dash":[4,2,1,2],"dashOffset":1});
    assert_eq!(props["stroke"], of("#00f"));
    assert_eq!(props["states"]["hover"]["stroke"], of("#ff0000"));
    // A list replaces another one, whatever its length.
    let props = resolved(&[used(&json!({"stroke":{"dash":[3,1]}}))]);
    assert_eq!(props["stroke"]["dash"], json!([3, 1]));
}

#[test]
fn a_merge_write_replaces_a_pattern_as_a_whole() {
    let first = icon(&json!({"stroke":{"color":"#000","dash":[4,2,1,2],"width":3}}));
    let patch = |stroke: Value| Operation::UpdateNode {
        merge: true,
        id: "it".into(),
        props: json!({ "stroke": stroke }),
    };
    let stroke = |ops: &[Operation]| {
        let snapshot = after(ops).unwrap();
        let it = snapshot.nodes.iter().find(|n| n.id == "it").unwrap();
        it.props["stroke"].clone()
    };
    let shorter = patch(json!({"dash":[2,2]}));
    let done = [first, shorter, patch(json!({"dash":null,"cap":"butt"}))];
    assert_eq!(
        stroke(&done[..2]),
        json!({"color":"#000","dash":[2,2],"width":3})
    );
    assert_eq!(
        stroke(&done),
        json!({"color":"#000","width":3,"cap":"butt"})
    );
}
