//! A pattern paint names a node: whoever changes, moves or deletes that node reaches the pattern,
//! through the engine that commits use and through the one that checks a project as a whole.
mod common;
use common::*;
use fagent_storage::*;
use serde_json::{json, Value};

fn pattern(id: &str) -> Value {
    json!({"type":"pattern","nodeId":id})
}

fn boxed(id: &str, parent: &str, fill: Value) -> Operation {
    let props = json!({"width":40,"height":40,"fill":fill});
    create(id, NodeKind::Rectangle, Some(parent), props)
}

fn fill(id: &str, fill: Value) -> Operation {
    Operation::UpdateNode {
        id: id.into(),
        props: json!({ "fill": fill }),
        merge: true,
    }
}

fn delete(id: &str) -> Operation {
    Operation::DeleteSubtree { id: id.into() }
}

#[test]
fn a_pattern_is_checked_whenever_its_node_changes() {
    let (_temp, store, p) = setup();
    let mut ops = initial();
    ops.extend([
        create(
            "other",
            NodeKind::Frame,
            Some("page"),
            json!({"width":320,"height":200}),
        ),
        boxed("dots", "frame", json!("#4338ca")),
        boxed("wall", "frame", pattern("dots")),
        boxed("away", "other", json!("#ffffff")),
        Operation::UpsertStyle {
            style: Style {
                id: "dotted".into(),
                name: "Dotted".into(),
                kind: "fill".into(),
                value: pattern("dots"),
            },
        },
        boxed("styled", "frame", json!({"styleId":"dotted"})),
    ]);
    p.apply_batch(request(&p, 0, "seed", ops)).unwrap();

    // The page of the pattern depends on the node: a guard on it sees a change of either.
    let context = edit_context(p.snapshot().unwrap(), vec!["page".into()]).unwrap();
    let keys = context["dependencies"].as_array().unwrap();
    assert!(keys.contains(&json!("node:dots")), "{context}");

    let move_away = |id: &str| Operation::ReparentNode {
        id: id.into(),
        parent_id: "other".into(),
        index: None,
    };
    for (name, ops, on, says) in [
        ("gone", vec![delete("dots")], "", "`dots` does not exist"),
        ("moved", vec![move_away("dots")], "", "another root frame"),
        (
            "itself",
            vec![fill("dots", pattern("wall"))],
            "",
            "need themselves",
        ),
        (
            "left",
            vec![delete("wall"), delete("dots")],
            "styled",
            "`dots` does not exist",
        ),
        (
            "far",
            vec![fill("away", json!({"styleId":"dotted"}))],
            "away",
            "another root frame",
        ),
    ] {
        let error = p.apply_batch(request(&p, 1, name, ops)).unwrap_err();
        assert!(error.message.contains(says), "{name}: {error:?}");
        let node = error.node.unwrap().node_id.unwrap();
        assert!(on.is_empty() || node == on, "{name}: {node}");
    }
    // What is beside it can change, and it can go with its patterns.
    let done = p.apply_batch(request(
        &p,
        1,
        "beside",
        vec![fill("dots", json!("#dc2626"))],
    ));
    assert_eq!(done.unwrap().committed_revision, 2);
    let all = vec![delete("wall"), delete("dots")];
    let copy = Operation::DuplicateSubtree {
        id: "frame".into(),
        prefix: "v2-".into(),
        parent_id: None,
        index: None,
    };
    // A style names one node, whoever uses it.
    let error = (p.apply_batch(request(&p, 2, "styled", vec![copy.clone()]))).unwrap_err();
    assert!(
        error.message.contains("a style with a pattern"),
        "{error:?}"
    );
    let copy = vec![delete("styled"), copy];
    p.apply_batch(request(&p, 2, "copy", copy)).unwrap();
    p.apply_batch(request(&p, 3, "together", all)).unwrap();
    let snapshot = p.snapshot().unwrap();
    let copied = snapshot.nodes.iter().find(|n| n.id == "v2-wall").unwrap();
    assert_eq!(copied.props["fill"], pattern("v2-dots"));

    // The style still names the first one, which is allowed while nothing uses it.
    let bundle = p.export_bundle();
    let imported = store.import_bundle("copy", &bundle.unwrap().bytes).unwrap();
    assert_eq!(imported.snapshot().unwrap().nodes, snapshot.nodes);
}
