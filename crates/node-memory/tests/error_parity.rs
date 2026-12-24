//! Batches where the engine once rejected with a different error than the reference
//! (`Candidate::apply` per operation + full `validate()`): the whole error, message and
//! node context included, must now be the reference's.
mod support;

use fagent_node_memory::{Operation, ProjectState};
use fagent_scene_input::{NodeKind, StorageError};
use serde_json::json;
use support::oracle::{brief, expected, same_error, Expected};
use support::scenario::base;
use support::*;

/// Applies `ops` to the state and to the reference; both must reject with the same
/// error, which is returned (per operation when `per_op`, end of batch otherwise).
fn same_rejection(state: &mut ProjectState, ops: &[Operation], per_op: bool) -> StorageError {
    let reference = match (expected(&state.to_snapshot(), ops), per_op) {
        (Expected::PerOp(e), true) | (Expected::EndOfBatch(e), false) => e,
        (Expected::PerOp(e) | Expected::EndOfBatch(e), _) => {
            panic!("reference rejects at another stage: {}", brief(&e))
        }
        (Expected::Accept(..), _) => panic!("reference accepts"),
    };
    let engine = state.apply(ops).expect_err("engine rejects");
    assert!(
        same_error(&engine, &reference),
        "errors differ\n engine:    {}\n reference: {}",
        brief(&engine),
        brief(&reference)
    );
    engine
}

/// Two chains of 100 groups, `a1`..`a100` and `b1`..`b100`, under `f1`.
fn two_chains() -> ProjectState {
    let mut prefix = Vec::new();
    for chain in ["a", "b"] {
        let mut parent = "f1".to_owned();
        for i in 1..=100 {
            let id = format!("{chain}{i}");
            prefix.push(create(&id, NodeKind::Group, &parent, json!({})));
            parent = id;
        }
    }
    base(&prefix)
}

/// After `b1` moves under `a100`, the walk up from `b100` passes `b100`..`b1` then
/// `a100`..`a1`. Moving `a{k}` under `b100` closes a cycle; the reference's walk (the
/// moved node, `b100`, then its ancestors) meets `a{k}` again within 128 entries only
/// for `k >= 73`, and fails on the depth otherwise.
#[test]
fn a_cycle_beyond_the_depth_walk_is_a_depth_error() {
    for (k, cycle) in [(1, false), (72, false), (73, true), (100, true)] {
        let mut state = two_chains();
        let ops = [reparent("b1", "a100"), reparent(&format!("a{k}"), "b100")];
        let error = same_rejection(&mut state, &ops, true);
        assert_eq!(error.op_index, Some(1));
        let message = match cycle {
            true => format!("Tree cycle detected: `b100` is `a{k}` or one of its descendants"),
            false => "Tree exceeds maximum depth 128".to_owned(),
        };
        assert_eq!(error.message, message, "a{k}");
    }
}

/// The batch closes a cycle `ms -> mp -> my -> ms` and a path of ten masters from
/// `mb`. The full check walks every master in id order and meets the cycle first.
#[test]
fn a_component_cycle_and_a_deep_path_report_the_full_walk_error() {
    let master = |id: &str| {
        create(
            id,
            NodeKind::Frame,
            "lib",
            json!({"width": 10, "height": 10, "component": {"name": id}}),
        )
    };
    let instance = |id: &str, parent: &str, target: &str| {
        create(
            id,
            NodeKind::Instance,
            parent,
            json!({"componentId": target}),
        )
    };
    let mut prefix: Vec<Operation> = ["ma", "mb", "mp", "ms", "my"]
        .into_iter()
        .map(master)
        .collect();
    prefix.extend((1..=7).map(|i| master(&format!("mx{i}"))));
    for i in 1..7 {
        let target = format!("mx{}", i + 1);
        prefix.push(instance(&format!("ix{i}"), &format!("mx{i}"), &target));
    }
    prefix.extend([
        instance("ia", "ma", "mx1"),
        instance("ip1", "mp", "mx1"),
        instance("ip2", "mp", "my"),
        instance("iy", "my", "ms"),
        instance("ib", "mb", "ms"),
    ]);
    let mut state = base(&prefix);
    let error = same_rejection(&mut state, &[instance("is", "ms", "mp")], false);
    assert_eq!(error.code, "INSTANCE_CYCLE");
}

/// Copying the chain `a1`..`a100` under its own end reads the chain before any write,
/// so the copy is one chain of 100 below depth 102 and fails on the depth at the copy
/// that crosses 128, with the reference's error and operation index.
#[test]
fn a_copy_under_its_own_chain_fails_on_the_depth() {
    let mut state = two_chains();
    let ops = [duplicate("a1", "c-", Some("a100"), None)];
    let error = same_rejection(&mut state, &ops, true);
    assert_eq!(error.op_index, Some(0));
    assert_eq!(error.message, "Tree exceeds maximum depth 128");
}

/// A virtual note anchor (`i1/m1t`: instance `i1` of `m1`) is stored on its instance;
/// an anchor that does not resolve fails with the reference's error and index.
#[test]
fn virtual_note_anchor_errors_match_candidate() {
    let note = |id: &str, node: &str| Operation::CreateNote {
        id: id.into(),
        node_id: node.into(),
        text: "Keep".into(),
        author: None,
    };
    for anchor in [
        "missing/m1t",
        "f1/a",
        "i1/m1",
        "i1/zz",
        "i1/m1t/x",
        "i2/m1t",
    ] {
        let mut state = base(&[]);
        let error = same_rejection(&mut state, &[note("n1", anchor)], true);
        assert_eq!(error.op_index, Some(0), "{anchor}");
        assert_eq!(error.field.as_deref(), Some("nodeId"), "{anchor}");
        assert_eq!(error.message, "Virtual node does not exist in its instance");
    }
    let mut state = base(&[note("n1", "i1/m1nt")]);
    let stored = state.to_snapshot().notes;
    assert_eq!(
        (
            stored[0].node_id.as_str(),
            stored[0].virtual_path.as_deref()
        ),
        ("i1", Some("m1nt"))
    );
    let error = same_rejection(&mut state, &[delete("m1nt"), note("n2", "i1/m1nt")], true);
    assert_eq!(error.op_index, Some(1));
}

/// Instances accept children (Task 59): an instance naming itself as parent is a cycle,
/// a child under a leaf names the new parent kinds, and the virtual slot node is
/// read-only with the slot route in the message, in both engines.
#[test]
fn instance_parents_and_virtual_slot_nodes() {
    let mut state = base(&[]);
    let own = [create(
        "x",
        NodeKind::Instance,
        "x",
        json!({"componentId":"m2"}),
    )];
    let error = same_rejection(&mut state, &own, true);
    assert!(
        error.message.starts_with("Tree cycle detected"),
        "{}",
        error.message
    );
    let error = same_rejection(&mut state, &[reparent("i1", "i1")], true);
    assert!(
        error.message.starts_with("Tree cycle detected"),
        "{}",
        error.message
    );
    let leaf = [create("x", NodeKind::Rectangle, "a", json!({}))];
    let error = same_rejection(&mut state, &leaf, true);
    assert!(error
        .message
        .ends_with("parent must be a page, frame, group or instance"));
    let under = [create("x", NodeKind::Rectangle, "i2/body", json!({}))];
    let error = same_rejection(&mut state, &under, true);
    assert_eq!(error.code, "INSTANCE_CHILD_READONLY");
    assert!(error
        .message
        .contains("create_node parentId i2 with props.slotId"));
}
