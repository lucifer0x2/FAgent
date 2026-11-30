//! Delta rules around slot content (Task 59): an edit inside large slot content checks
//! only the edited node where it is placed, and members deferred at an instance are
//! checked through the outermost enclosing instance, as full validation checks them.
use super::{affected, facts, validate_batch, Batch};
use crate::validate::Candidate;
use crate::{NodeKind, Operation, Snapshot, MAX_NODES};
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn snapshot(extra: Vec<Value>) -> Snapshot {
    let mut nodes = vec![
        json!({"id":"lib","kind":"page","parentId":null,"sortKey":0,"props":{}}),
        json!({"id":"dlg","kind":"frame","parentId":"lib","sortKey":0,"props":{
            "component":{"name":"Dialog"},"width":200,"layout":{"mode":"column"}}}),
        json!({"id":"body","kind":"frame","parentId":"dlg","sortKey":0,"props":{
            "slot":true,"width":"fill","layout":{"mode":"column"}}}),
        json!({"id":"p","kind":"page","parentId":null,"sortKey":1,"props":{}}),
        json!({"id":"f","kind":"frame","parentId":"p","sortKey":0,"props":{"width":400,"height":400}}),
    ];
    nodes.extend(extra);
    serde_json::from_value(json!({
        "schemaVersion":4,"projectId":"p","slug":"p","name":"p","revision":1,
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"},
        "tokens":[],"styles":[],"assets":[],"fonts":[],"notes":[],"nodes":nodes
    }))
    .unwrap()
}

fn node(id: &str, kind: &str, parent: &str, props: Value) -> Value {
    json!({"id":id,"kind":kind,"parentId":parent,"sortKey":0,"props":props})
}

/// Applies `ops`; returns the candidate after them and the batch's changed ids.
fn apply(before: &Candidate, ops: &[Value]) -> (Candidate, Vec<String>, Vec<String>) {
    let mut after = before.clone();
    let mut changed = BTreeSet::new();
    for op in ops {
        let op: Operation = serde_json::from_value(op.clone()).unwrap();
        after.apply(&op, &mut changed).unwrap();
    }
    let deleted = (before.nodes.keys())
        .filter(|id| !after.nodes.contains_key(*id))
        .cloned()
        .collect();
    (after, changed.into_iter().collect(), deleted)
}

/// Full validation and the delta rules agree; returns whether the batch is accepted.
fn judge(before: &Candidate, ops: &[Value]) -> bool {
    let (after, nodes, deleted) = apply(before, ops);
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
    let full = after.validate();
    assert_eq!(
        full.is_ok(),
        delta.is_ok(),
        "{ops:?}: {full:?} / {:?}",
        delta.err()
    );
    full.is_ok()
}

#[test]
fn an_edit_inside_large_slot_content_checks_only_that_node() {
    let mut extra = vec![
        node("d", "instance", "f", json!({"componentId":"dlg"})),
        node(
            "list",
            "frame",
            "d",
            json!({"slotId":"body","width":"fill",
            "layout":{"mode":"column"}}),
        ),
    ];
    for i in 0..2_000 {
        extra.push(node(
            &format!("r{i}"),
            "rectangle",
            "list",
            json!({"width":"fill","height":2}),
        ));
    }
    let before = Candidate::from_snapshot(&snapshot(extra));
    before.validate().unwrap();
    let edit = [json!({"op":"update_node","id":"r7","props":{"width":"50%"},"merge":true})];
    let (after, nodes, deleted) = apply(&before, &edit);
    let batch = Batch {
        nodes: &nodes,
        deleted: &deleted,
        notes: &[],
        tokens: &[],
        styles: &[],
        max_nodes: MAX_NODES,
    };
    let affected = affected::collect(&before, &after, &batch);
    assert!(!affected.nodes.contains("d"));
    let members: Vec<&str> = affected.enclosed["d"].iter().map(String::as_str).collect();
    assert_eq!(members, ["r7"]);
    assert!(judge(&before, &edit));
}

/// `z` fills its body with instance `x`, which stretches across `z`'s hugging body and
/// holds `c`. Checked through `x` alone, `c` would stop at the authored instance `z`.
#[test]
fn members_deferred_at_an_instance_are_checked_through_the_outermost_one() {
    let before = Candidate::from_snapshot(&snapshot(vec![
        node(
            "z",
            "instance",
            "f",
            json!({"componentId":"dlg","overrides":{"body":{
            "width":"hug","layout":{"mode":"column","align":"stretch"}}}}),
        ),
        node(
            "x",
            "instance",
            "z",
            json!({"componentId":"dlg","slotId":"body","width":"fill"}),
        ),
        node(
            "c",
            "rectangle",
            "x",
            json!({"slotId":"body","width":10,"height":4}),
        ),
    ]));
    before.validate().unwrap();
    let update =
        |id: &str, props: Value| json!({"op":"update_node","id":id,"props":props,"merge":true});
    // A slot-content member: c's percentage reaches z's hugging body.
    assert!(!judge(&before, &[update("c", json!({"width":"50%"}))]));
    // A member instance: x's own slot becomes a percentage of that body too.
    assert!(!judge(
        &before,
        &[update("x", json!({"overrides":{"body":{"width":"50%"}}}))]
    ));
    // Fixed sizes stay valid.
    assert!(judge(&before, &[update("c", json!({"width":20}))]));
}
