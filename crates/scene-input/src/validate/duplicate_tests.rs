//! `duplicate_subtree` on the reference `Candidate`: ids, order, placement, reference
//! remapping and every planner error.
use super::super::Candidate;
use super::*;
use crate::{Operation, Snapshot, MAX_NODES};
use serde_json::json;
use std::collections::BTreeSet;

fn snapshot() -> Snapshot {
    let fade = |trigger: &str| {
        json!([{"name":"fade","on":"hover","triggerNodeId":trigger,"duration":200,
            "keyframes":[{"opacity":0.5}]}])
    };
    serde_json::from_value(json!({
        "schemaVersion":4,"projectId":"p","slug":"p","name":"p","revision":1,
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"},
        "tokens":[],"styles":[],"assets":[],"fonts":[],
        "notes":[{"id":"n1","nodeId":"card","text":"Check"}],
        "nodes":[
            {"id":"p","parentId":null,"sortKey":0,"kind":"page","props":{"name":"One"}},
            {"id":"home","parentId":"p","sortKey":0,"kind":"frame","props":{"width":400,"height":400,
                "flowStart":"main","links":[{"to":"detail","on":"click","action":"navigate"}]}},
            {"id":"card","parentId":"home","sortKey":0,"kind":"frame","props":{"width":100,"height":50,
                "links":[{"to":"detail","on":"click","action":"navigate"}]}},
            {"id":"bg","parentId":"card","sortKey":0,"kind":"rectangle","props":{"width":10,"height":10,
                "animations":fade("card")}},
            {"id":"dot","parentId":"card","sortKey":1,"kind":"rectangle","props":{"width":4,"height":4,
                "animations":fade("home")}},
            {"id":"after","parentId":"home","sortKey":1,"kind":"rectangle","props":{"width":10,"height":10}},
            {"id":"i","parentId":"home","sortKey":2,"kind":"instance","props":{"componentId":"m",
                "overrides":{"mx":{"opacity":0.5}}}},
            {"id":"detail","parentId":"p","sortKey":1,"kind":"frame","props":{"width":400,"height":400}},
            {"id":"m","parentId":"p","sortKey":2,"kind":"frame","props":{"width":40,"height":40,
                "component":{"name":"M"}}},
            {"id":"mx","parentId":"m","sortKey":0,"kind":"rectangle","props":{"width":4,"height":4}}
        ]
    }))
    .unwrap()
}

fn dup(id: &str, prefix: &str, parent_id: Option<&str>, index: Option<usize>) -> Operation {
    Operation::DuplicateSubtree {
        id: id.into(),
        prefix: prefix.into(),
        parent_id: parent_id.map(Into::into),
        index,
    }
}

/// Applies `ops` as a batch does and validates the result in full.
fn run(ops: &[Operation]) -> Result<(Candidate, BTreeSet<String>)> {
    let mut c = Candidate::from_snapshot(&snapshot());
    let mut changed = BTreeSet::new();
    for (index, op) in ops.iter().enumerate() {
        c.apply(op, &mut changed).map_err(|e| e.at(index))?;
    }
    c.prune_links(&mut changed);
    c.validate()?;
    Ok((c, changed))
}

fn children(c: &Candidate, id: &str) -> Vec<String> {
    let lookup: &dyn Lookup = c;
    let nodes = match id {
        "" => lookup.pages(),
        _ => lookup.children(id),
    };
    nodes.iter().map(|n| n.id.clone()).collect()
}

fn error(ops: &[Operation]) -> StorageError {
    run(ops).err().expect("the batch fails")
}

#[test]
fn copies_follow_the_source_in_pre_order_with_its_props() {
    let (c, changed) = run(&[dup("card", "v2-", None, None)]).unwrap();
    assert_eq!(children(&c, "home"), ["card", "v2-card", "after", "i"]);
    assert_eq!(children(&c, "v2-card"), ["v2-bg", "v2-dot"]);
    let expected = [("bg", "v2-bg"), ("card", "v2-card"), ("dot", "v2-dot")];
    let map: BTreeMap<String, String> = expected
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    assert_eq!(c.id_map(), &BTreeMap::from([(0, map)]));
    for id in ["v2-card", "v2-bg", "v2-dot", "after", "i"] {
        assert!(changed.contains(id), "{id} not changed");
    }
    // Links and triggers inside the copy are remapped, outside ones kept; no notes.
    assert_eq!(c.nodes["v2-card"].props["links"][0]["to"], "detail");
    assert_eq!(
        c.nodes["v2-bg"].props["animations"][0]["triggerNodeId"],
        "v2-card"
    );
    assert_eq!(
        c.nodes["v2-dot"].props["animations"][0]["triggerNodeId"],
        "home"
    );
    assert_eq!(c.nodes["v2-dot"].props["width"], 4);
    assert_eq!(c.notes.len(), 1);
    assert!(c.deleted_note_ids().is_empty());
}

#[test]
fn explicit_parent_appends_and_index_places() {
    let (c, _) = run(&[dup("after", "v2-", Some("detail"), None)]).unwrap();
    assert_eq!(children(&c, "detail"), ["v2-after"]);
    let (c, _) = run(&[dup("after", "x", Some("home"), Some(0))]).unwrap();
    assert_eq!(children(&c, "home"), ["xafter", "card", "after", "i"]);
    let (c, _) = run(&[dup("dot", "x", Some("home"), None)]).unwrap();
    assert_eq!(children(&c, "home"), ["card", "after", "i", "xdot"]);
}

#[test]
fn a_parent_inside_the_source_copies_the_subtree_once() {
    let (c, _) = run(&[dup("card", "v2-", Some("card"), None)]).unwrap();
    assert_eq!(children(&c, "card"), ["bg", "dot", "v2-card"]);
    assert_eq!(children(&c, "v2-card"), ["v2-bg", "v2-dot"]);
    assert_eq!(c.id_map()[&0].len(), 3);
}

#[test]
fn a_page_copy_remaps_links_between_its_frames_and_drops_flow_start() {
    let (c, _) = run(&[dup("p", "c-", None, None)]).unwrap();
    assert_eq!(children(&c, ""), ["p", "c-p"]);
    assert_eq!(c.nodes["c-home"].props["links"][0]["to"], "c-detail");
    assert!(c.nodes["c-home"].props.get("flowStart").is_none());
    assert_eq!(c.nodes["home"].props["flowStart"], "main");
    // A copied master is a new master with the same name; instances keep their master.
    assert_eq!(c.nodes["c-m"].props["component"]["name"], "M");
    assert_eq!(c.nodes["c-i"].props["componentId"], "m");
    assert_eq!(
        c.nodes["c-i"].props["overrides"],
        json!({"mx":{"opacity":0.5}})
    );
    assert_eq!(c.id_map()[&0].len(), 10);
}

#[test]
fn one_batch_may_copy_a_source_twice() {
    let ops = [
        dup("dot", "a", None, None),
        Operation::DeleteSubtree { id: "after".into() },
        dup("dot", "b", None, None),
    ];
    let (c, _) = run(&ops).unwrap();
    assert_eq!(children(&c, "card"), ["bg", "dot", "bdot", "adot"]);
    let keys: Vec<usize> = c.id_map().keys().copied().collect();
    assert_eq!(keys, [0, 2]);
    assert_eq!(c.id_map()[&2]["dot"], "bdot");
}

#[test]
fn planner_errors_name_the_field_and_node() {
    for prefix in ["", "a b", "a/", &"p".repeat(MAX_DUPLICATE_PREFIX + 1)] {
        let e = error(&[dup("card", prefix, None, None)]);
        assert_eq!(
            (e.code.as_str(), e.field.as_deref()),
            ("VALIDATION_FAILED", Some("prefix"))
        );
    }
    let e = error(&[dup("missing", "x", None, None)]);
    assert_eq!(e.field.as_deref(), Some("id"));
    assert!(e.message.contains("missing"), "{}", e.message);
    let e = error(&[dup("card", &"p".repeat(125), None, None)]);
    assert_eq!(e.field.as_deref(), Some("prefix"));
    let node = e.node.as_ref().and_then(|n| n.node_id.as_deref());
    assert_eq!(node, Some("card"), "{}", e.message);
    assert!(e.message.contains("129 characters"), "{}", e.message);
    let taken = Operation::CreateNode {
        id: "v2-dot".into(),
        kind: NodeKind::Rectangle,
        parent_id: Some("home".into()),
        props: json!({"width":1,"height":1}),
        index: None,
    };
    let e = error(&[taken, dup("card", "v2-", None, None)]);
    assert_eq!((e.field.as_deref(), e.op_index), (Some("prefix"), Some(1)));
    assert!(e.message.contains("v2-dot"), "{}", e.message);
}

#[test]
fn virtual_ids_and_create_errors_are_reported_as_create_node_does() {
    let e = error(&[dup("i/mx", "x", None, None)]);
    assert_eq!(e.code, "INSTANCE_CHILD_READONLY");
    let e = error(&[dup("card", "x", Some("i/mx"), None)]);
    assert_eq!(e.code, "INSTANCE_CHILD_READONLY");
    let e = error(&[dup("card", "x", Some("nowhere"), None)]);
    assert_eq!(e.field.as_deref(), Some("parentId"), "{}", e.message);
    let e = error(&[dup("card", "x", None, Some(9))]);
    assert_eq!(e.code, "VALIDATION_FAILED");
    let e = error(&[dup("p", "x", Some("home"), None)]);
    assert_eq!(e.code, "VALIDATION_FAILED");
    // A copy id that is a note id is a prefix collision, like an existing node id.
    let note = Operation::CreateNote {
        id: "v2-bg".into(),
        node_id: "home".into(),
        text: "x".into(),
        author: None,
    };
    let e = error(&[note, dup("card", "v2-", None, None)]);
    assert_eq!((e.field.as_deref(), e.op_index), (Some("prefix"), Some(1)));
    let node = e.node.as_ref().and_then(|n| n.node_id.as_deref());
    assert_eq!(node, Some("v2-bg"), "{}", e.message);
    assert!(e.message.contains("note"), "{}", e.message);
}

#[test]
fn an_outside_trigger_must_stay_an_ancestor_of_the_copy() {
    // `dot` triggers on `home`, outside `card`: fine under `home` or inside the card.
    for parent in [None, Some("home"), Some("card")] {
        let (c, _) = run(&[dup("card", "v2-", parent, None)]).unwrap();
        let dot = &c.nodes["v2-dot"].props["animations"][0];
        assert_eq!(dot["triggerNodeId"], "home");
        let bg = &c.nodes["v2-bg"].props["animations"][0];
        assert_eq!(bg["triggerNodeId"], "v2-card");
    }
    // Under `detail` it would not be an ancestor: rejected on the operation, naming it.
    let e = error(&[dup("card", "v2-", Some("detail"), None)]);
    assert_eq!(
        (e.field.as_deref(), e.op_index),
        (Some("parentId"), Some(0))
    );
    let node = e.node.as_ref().and_then(|n| n.node_id.as_deref());
    assert_eq!(node, Some("dot"), "{}", e.message);
    assert!(e.message.contains("v2-dot"), "{}", e.message);
}

#[test]
fn copies_that_would_overflow_the_node_cap_fail_on_their_operation() {
    let c = Candidate::from_snapshot(&snapshot());
    let room = c.nodes.len() + 3;
    plan_duplicate(&c, "card", "x", None, None, room).unwrap();
    let e = plan_duplicate(&c, "card", "x", None, None, room - 1).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("nodes"));
    assert!(
        e.message.contains(&format!("exceeds {}", room - 1)),
        "{}",
        e.message
    );
}

#[test]
fn more_than_the_cap_is_rejected_before_any_copy() {
    let mut s = snapshot();
    let template = s.nodes.iter().find(|n| n.id == "bg").unwrap().clone();
    for i in 0..MAX_DUPLICATE_NODES {
        let mut node = template.clone();
        node.id = format!("r{i}");
        node.parent_id = Some("detail".into());
        node.props = json!({"width":1,"height":1});
        s.nodes.push(node);
    }
    let c = Candidate::from_snapshot(&s);
    let e = plan_duplicate(&c, "detail", "x", None, None, MAX_NODES).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("id"));
    assert!(e.message.contains("10001 nodes"), "{}", e.message);
    let plan = plan_duplicate(&c, "home", "x", None, None, MAX_NODES).unwrap();
    assert_eq!(plan.copies[0].index, Some(1));
    assert_eq!(plan.copies[1].index, None);
}
