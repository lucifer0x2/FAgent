//! Slots (Task 59) on the reference `Candidate`: expansion ids and parents, placed size
//! context, every slot error, nested instances, same-master content, and the delta rules
//! agreeing with full validation.
use super::super::delta::{facts, validate_batch, Batch};
use super::super::Candidate;
use crate::{instances::expand, Node, NodeKind, Operation, Snapshot, MAX_NODES};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// A `Dialog` master with slots `body` (fill width) and `footer`, and an instance `d` on
/// a root frame whose `c1` fills the body.
fn snapshot() -> Snapshot {
    let node = |id: &str, kind: &str, parent: Option<&str>, props: Value| json!({"id":id,"kind":kind,"parentId":parent,"sortKey":0,"props":props});
    serde_json::from_value(json!({
        "schemaVersion":4,"projectId":"p","slug":"p","name":"p","revision":1,
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"},
        "tokens":[],"styles":[],"assets":[],"fonts":[],"notes":[],
        "nodes":[
            node("lib", "page", None, json!({})),
            node("dlg", "frame", Some("lib"), json!({"component":{"name":"Dialog"},"width":200,
                "layout":{"mode":"column","gap":4}})),
            node("head", "rectangle", Some("dlg"), json!({"width":"fill","height":20})),
            node("body", "frame", Some("dlg"), json!({"slot":true,"width":"fill",
                "layout":{"mode":"column"}})),
            node("footer", "frame", Some("dlg"), json!({"slot":true,"width":40,"height":10})),
            node("p", "page", None, json!({})),
            node("f", "frame", Some("p"), json!({"width":400,"height":400})),
            node("d", "instance", Some("f"), json!({"componentId":"dlg"})),
            node("c1", "frame", Some("d"), json!({"slotId":"body","width":"fill","height":10,
                "layout":{"mode":"row"}})),
            node("c2", "rectangle", Some("c1"), json!({"width":"50%","height":4})),
        ]
    }))
    .unwrap()
}

fn ops(values: &[Value]) -> Vec<Operation> {
    values
        .iter()
        .map(|v| serde_json::from_value(v.clone()).unwrap())
        .collect()
}

fn create(id: &str, kind: &str, parent: &str, props: Value) -> Value {
    json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props})
}

fn update(id: &str, props: Value) -> Value {
    json!({"op":"update_node","id":id,"props":props,"merge":true})
}

/// Applies `values` to `before` and validates the result in full and with the delta
/// rules; both must agree. Returns the full result and the candidate.
fn run_on(before: &Candidate, values: &[Value]) -> (crate::Result<()>, Candidate) {
    let mut after = before.clone();
    let mut changed = BTreeSet::new();
    for (index, op) in ops(values).iter().enumerate() {
        if let Err(e) = after.apply(op, &mut changed) {
            return (Err(e.at(index)), after);
        }
    }
    let full = after.validate();
    let nodes: Vec<String> = changed
        .into_iter()
        .filter(|id| after.nodes.contains_key(id))
        .collect();
    let deleted: Vec<String> = (before.nodes.keys())
        .filter(|id| !after.nodes.contains_key(*id))
        .cloned()
        .collect();
    let batch = Batch {
        nodes: &nodes,
        deleted: &deleted,
        notes: &[],
        tokens: &[],
        styles: &[],
        max_nodes: MAX_NODES,
    };
    let instances = before
        .nodes
        .values()
        .filter(|n| n.kind == NodeKind::Instance);
    let base = facts(before, instances.map(|n| n.id.as_str()));
    let delta = validate_batch(before, &after, &batch, &base);
    assert_eq!(
        full.is_ok(),
        delta.is_ok(),
        "{values:?}: {full:?} / {:?}",
        delta.err()
    );
    if let Ok(next) = delta {
        assert_eq!(next.total(), expand_all(&after).len(), "{values:?}");
    }
    (full, after)
}

fn base() -> Candidate {
    let c = Candidate::from_snapshot(&snapshot());
    c.validate().unwrap();
    c
}

fn run(values: &[Value]) -> crate::Result<()> {
    run_on(&base(), values).0
}

fn expand_all(c: &Candidate) -> Vec<Node> {
    expand(&c.nodes.values().cloned().collect::<Vec<_>>()).unwrap()
}

fn failure(values: &[Value]) -> (String, String, String) {
    let e = run(values).unwrap_err();
    let node = e.node.as_ref().and_then(|n| n.node_id.clone());
    (
        e.field.unwrap_or_default(),
        e.message,
        node.unwrap_or_default(),
    )
}

#[test]
fn slot_content_keeps_authored_ids_under_the_slot_node() {
    let nodes = expand_all(&base());
    let ids: Vec<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    let unique: BTreeSet<&str> = ids.iter().copied().collect();
    assert_eq!(unique.len(), ids.len(), "{ids:?}");
    let parent = |id: &str| nodes.iter().find(|n| n.id == id).unwrap().parent_id.clone();
    assert_eq!(parent("c1").as_deref(), Some("d/body"));
    assert_eq!(parent("c2").as_deref(), Some("c1"));
    assert_eq!(parent("d/body").as_deref(), Some("d"));
    let root = nodes.iter().find(|n| n.id == "d").unwrap();
    assert!(root.props.get("slotId").is_none());
    let c = base();
    let instances = c.nodes.values().filter(|n| n.kind == NodeKind::Instance);
    assert_eq!(
        facts(&c, instances.map(|n| n.id.as_str())).total(),
        nodes.len()
    );
}

#[test]
fn placed_size_context_decides_fill_and_percentages() {
    // The body fills the master's 200 px: c1 fills it and c2 takes 50% of c1.
    run(&[]).unwrap();
    // A hugging body (instance override) has no width for c1 to fill.
    let (field, message, _) =
        failure(&[update("d", json!({"overrides":{"body":{"width":"hug"}}}))]);
    assert_eq!(field, "width");
    assert!(message.contains("Fill inside a hug axis"), "{message}");
    // A fixed c1 inside a hugging body still gives c2 a definite parent.
    run(&[
        update("d", json!({"overrides":{"body":{"width":"hug"}}})),
        update("c1", json!({"width":120})),
    ])
    .unwrap();
    // A percentage straight in the hugging slot is not definite.
    let (field, message, _) = failure(&[
        update("d", json!({"overrides":{"body":{"width":"hug"}}})),
        update("c1", json!({"width":"50%"})),
    ]);
    assert_eq!(field, "width");
    assert!(message.contains("definite parent"), "{message}");
    // The instance's own size never matters: d sets no width, the slot decides.
    run(&[update(
        "d",
        json!({"overrides":{"body":{"layout":{"mode":"row"}}}}),
    )])
    .unwrap();
}

#[test]
fn slot_id_errors_name_the_field_and_list_the_slots() {
    let (field, message, node) =
        failure(&[create("x", "rectangle", "d", json!({"width":4,"height":4}))]);
    assert_eq!((field.as_str(), node.as_str()), ("props.slotId", "x"));
    assert!(
        message.contains("need slotId; slots of master `dlg`: body, footer"),
        "{message}"
    );
    let e = run(&[create(
        "x",
        "rectangle",
        "d",
        json!({"slotId":"bdy","width":4,"height":4}),
    )])
    .unwrap_err();
    assert_eq!(e.field.as_deref(), Some("props.slotId"));
    assert_eq!(e.node.unwrap().suggestion.as_deref(), Some("body"));
    // A frame of the master that is no slot, and a slot of another master.
    for target in ["head", "other"] {
        let (field, message, _) = failure(&[
            create(
                "m2",
                "frame",
                "lib",
                json!({"component":{"name":"M2"},"width":10,"height":10}),
            ),
            create(
                "other",
                "frame",
                "m2",
                json!({"slot":true,"width":4,"height":4}),
            ),
            create(
                "x",
                "rectangle",
                "d",
                json!({"slotId":target,"width":4,"height":4}),
            ),
        ]);
        assert_eq!(field, "props.slotId");
        assert!(
            message.contains("is not a slot of the instance's master"),
            "{message}"
        );
    }
    let (field, message, _) = failure(&[create(
        "x",
        "rectangle",
        "f",
        json!({"slotId":"body","width":4,"height":4}),
    )]);
    assert_eq!(field, "props.slotId");
    assert!(message.contains("is no instance"), "{message}");
}

#[test]
fn slot_marker_errors() {
    let cases = [
        // Not true.
        vec![update("footer", json!({"slot":false}))],
        // Outside a master.
        vec![create(
            "x",
            "frame",
            "f",
            json!({"slot":true,"width":4,"height":4}),
        )],
        // On the master root.
        vec![update("dlg", json!({"slot":true}))],
        // A child added to a slot.
        vec![create(
            "x",
            "rectangle",
            "footer",
            json!({"width":4,"height":4}),
        )],
        // On a frame with children.
        vec![
            create("box", "frame", "dlg", json!({"width":10,"height":10})),
            create("x", "rectangle", "box", json!({"width":4,"height":4})),
            update("box", json!({"slot":true})),
        ],
    ];
    for case in &cases {
        let (field, _, _) = failure(case);
        assert_eq!(field, "props.slot", "{case:?}");
    }
    // `slot` is a frame key: a rectangle fails the catalog check.
    let e = run(&[update("head", json!({"slot":true}))]).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("props.slot"));
    assert!(e.message.contains("Only frames support"), "{}", e.message);
}

#[test]
fn master_edits_that_drop_a_filled_slot_fail_naming_the_child() {
    for edit in [
        json!({"op":"delete_subtree","id":"body"}),
        update("body", json!({"slot":null})),
    ] {
        let (field, _, node) = failure(std::slice::from_ref(&edit));
        assert_eq!(
            (field.as_str(), node.as_str()),
            ("props.slotId", "c1"),
            "{edit}"
        );
    }
    // A slot moved out of its master fails as a marker (or as the child's target).
    let (field, _, _) = failure(&[json!({"op":"reparent_node","id":"body","parentId":"f"})]);
    assert!(field == "props.slot" || field == "props.slotId", "{field}");
    // Retargeting the instance rechecks its children too.
    let (field, _, node) = failure(&[
        create(
            "m2",
            "frame",
            "lib",
            json!({"component":{"name":"M2"},"width":10,"height":10}),
        ),
        update("d", json!({"componentId":"m2"})),
    ]);
    assert_eq!((field.as_str(), node.as_str()), ("props.slotId", "c1"));
}

#[test]
fn nested_instances_cannot_take_slot_content_yet() {
    let (field, message, _) = failure(&[
        create(
            "box",
            "frame",
            "lib",
            json!({"component":{"name":"Box"},"width":300,"height":300}),
        ),
        create("inner", "instance", "box", json!({"componentId":"dlg"})),
        create(
            "x",
            "rectangle",
            "inner",
            json!({"slotId":"body","width":4,"height":4}),
        ),
    ]);
    assert_eq!(field, "parentId");
    assert!(message.contains("not supported yet"), "{message}");
    // Moving a filled instance into a master, or making its frame a master, fails alike.
    let master = create(
        "box",
        "frame",
        "lib",
        json!({"component":{"name":"Box"},"width":300,"height":300}),
    );
    for edit in [
        vec![update("f", json!({"component":{"name":"F"}}))],
        vec![
            master,
            json!({"op":"reparent_node","id":"d","parentId":"box"}),
        ],
    ] {
        let (field, message, _) = failure(&edit);
        assert!(
            field == "parentId" && message.contains("not supported yet"),
            "{edit:?}: {field} {message}"
        );
    }
}

#[test]
fn an_instance_of_the_same_master_in_slot_content_is_no_cycle() {
    let (result, after) = run_on(
        &base(),
        &[create(
            "d2",
            "instance",
            "d",
            json!({"componentId":"dlg","slotId":"body"}),
        )],
    );
    result.unwrap();
    let nodes = expand_all(&after);
    let parent = |id: &str| nodes.iter().find(|n| n.id == id).unwrap().parent_id.clone();
    assert_eq!(parent("d2").as_deref(), Some("d/body"));
    assert_eq!(parent("d2/body").as_deref(), Some("d2"));
    // Slot nesting counts toward the component depth limit of 8.
    let mut values = Vec::new();
    let mut parent = "d".to_string();
    for level in 0..8 {
        let id = format!("n{level}");
        values.push(create(
            &id,
            "instance",
            &parent,
            json!({"componentId":"dlg","slotId":"body"}),
        ));
        parent = id;
    }
    let e = run(&values).unwrap_err();
    assert_eq!(e.code, "INSTANCE_DEPTH");
    // A master containing an instance of itself is still a cycle.
    let e = run(&[create(
        "loop",
        "instance",
        "dlg",
        json!({"componentId":"dlg"}),
    )])
    .unwrap_err();
    assert_eq!(e.code, "INSTANCE_CYCLE");
    assert_eq!(e.node.unwrap().node_id.as_deref(), Some("dlg"));
}

#[test]
fn writes_on_slot_content_and_virtual_parents() {
    // Slot content is authored: update, reorder, reparent between slots and delete work.
    run(&[
        update("c1", json!({"height":12})),
        create(
            "c0",
            "rectangle",
            "d",
            json!({"slotId":"footer","width":4,"height":4}),
        ),
        json!({"op":"reorder_node","id":"c0","index":0}),
        json!({"op":"reparent_node","id":"c2","parentId":"d"}),
        update("c2", json!({"slotId":"footer","width":4})),
    ])
    .unwrap();
    run(&[json!({"op":"delete_subtree","id":"c1"})]).unwrap();
    let e = run(&[create(
        "x",
        "rectangle",
        "d/body",
        json!({"width":4,"height":4}),
    )])
    .unwrap_err();
    assert_eq!(e.code, "INSTANCE_CHILD_READONLY");
    assert!(
        e.message
            .contains("create_node parentId d with props.slotId"),
        "{}",
        e.message
    );
    // Deleting the instance deletes its slot content.
    let (result, after) = run_on(&base(), &[json!({"op":"delete_subtree","id":"d"})]);
    result.unwrap();
    assert!(!after.nodes.contains_key("c1") && !after.nodes.contains_key("c2"));
}

#[test]
fn a_component_master_cannot_be_slot_content() {
    let master = json!({"slotId":"body","component":{"name":"Inner"},"width":10,"height":10});
    let (field, message, node) = failure(&[create("inner", "frame", "d", master)]);
    assert_eq!(
        (field.as_str(), node.as_str()),
        ("props.component", "inner")
    );
    assert!(
        message.contains("slot content of instance `d`"),
        "{message}"
    );
    // Deeper in the content, and the instance's own master moved into its slot.
    let deeper = json!({"component":{"name":"Inner"},"width":10,"height":10});
    let (field, _, node) = failure(&[create("inner", "frame", "c1", deeper)]);
    assert_eq!(
        (field.as_str(), node.as_str()),
        ("props.component", "inner")
    );
    let (field, _, node) = failure(&[
        json!({"op":"reparent_node","id":"dlg","parentId":"d"}),
        update("dlg", json!({"slotId":"body"})),
    ]);
    assert_eq!((field.as_str(), node.as_str()), ("props.component", "dlg"));
}

/// Slot content takes its theme scope from where it is placed: the slot, its master
/// ancestors, then the instance (its own theme, else the master root's).
#[test]
fn slot_content_resolves_its_theme_at_the_placement() {
    let token = json!({"op":"upsert_token","token":{"id":"dim","name":"Dim","type":"dimension",
        "value":{"default":0,"themes":{"night":50}}}});
    // Wrapping needs a positive width: 0 by default, 50 under night.
    let row = create(
        "w",
        "frame",
        "d",
        json!({"slotId":"footer","width":{"tokenId":"dim"},"height":4,
            "layout":{"mode":"row","wrap":true}}),
    );
    let (field, _, _) = failure(&[token.clone(), row.clone()]);
    assert_eq!(field, "width");
    run(&[
        token.clone(),
        update("footer", json!({"theme":"night"})),
        row.clone(),
    ])
    .unwrap();
    run(&[
        token.clone(),
        update("dlg", json!({"theme":"night"})),
        row.clone(),
    ])
    .unwrap();
    // The instance's own theme replaces the master root's.
    let (field, _, _) = failure(&[
        token.clone(),
        update("dlg", json!({"theme":"night"})),
        update("d", json!({"theme":"default"})),
        row.clone(),
    ]);
    assert_eq!(field, "width");
    run(&[
        token.clone(),
        update("d", json!({"theme":"night"})),
        row.clone(),
    ])
    .unwrap();
    // Dropping the slot's theme later fails in both engines (the users of the master).
    let (result, themed) = run_on(
        &base(),
        &[token, update("footer", json!({"theme":"night"})), row],
    );
    result.unwrap();
    let (result, _) = run_on(&themed, &[update("footer", json!({"theme":null}))]);
    assert_eq!(result.unwrap_err().field.as_deref(), Some("width"));
}
