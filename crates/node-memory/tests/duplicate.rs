//! `duplicate_subtree` on the engine against the reference (`Candidate::apply` per
//! operation + full `validate()`): rows, changed ids, `idMap`, the delta's upserted rows
//! (renumbered siblings included) and every error, message and node context included.
mod support;

use fagent_node_memory::{Delta, Limits, Operation, ProjectState};
use fagent_scene_input::NodeKind;
use serde_json::json;
use support::oracle::Expected;
use support::oracle::{brief, changed_difference, expected, same_error, state_difference};
use support::scenario::base;
use support::*;

/// Applies `ops` to the state and to the reference; both must accept with the same
/// rows, changed ids and id map.
fn same_acceptance(state: &mut ProjectState, ops: &[Operation]) -> Delta {
    let (candidate, changed) = match expected(&state.to_snapshot(), ops) {
        Expected::Accept(candidate, changed) => (candidate, changed),
        Expected::PerOp(e) | Expected::EndOfBatch(e) => {
            panic!("reference rejects: {}", brief(&e))
        }
    };
    let delta = state.apply(ops).expect("engine accepts");
    assert_eq!(state_difference(state, &candidate), None);
    assert_eq!(changed_difference(&delta, &changed), None);
    assert_eq!(&delta.id_map, candidate.id_map());
    assert_rebuild_matches(state);
    delta
}

/// Both reject with the same error, which is returned.
fn same_rejection(state: &mut ProjectState, ops: &[Operation]) -> fagent_scene_input::StorageError {
    let reference = match expected(&state.to_snapshot(), ops) {
        Expected::PerOp(e) | Expected::EndOfBatch(e) => e,
        Expected::Accept(..) => panic!("reference accepts {ops:?}"),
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

fn map(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

#[test]
fn a_copy_follows_its_source_and_renumbers_later_siblings() {
    let mut state = load(small());
    let delta = same_acceptance(&mut state, &[duplicate("b", "d-", None, None)]);
    assert_eq!(kids(&state, "f1"), ["b", "d-b", "a", "c", "g"]);
    assert_eq!(delta.id_map[&0], map(&[("b", "d-b")]));
    for id in ["d-b", "a", "c", "g"] {
        assert!(delta.nodes.upserted.contains(&id.to_owned()), "{id}");
    }
    let delta = same_acceptance(&mut state, &[duplicate("g", "d-", Some("f2"), None)]);
    assert_eq!(kids(&state, "f2"), ["i2", "d-g"]);
    assert_eq!(kids(&state, "d-g"), ["d-gt", "d-i1"]);
    let pairs = [("g", "d-g"), ("gt", "d-gt"), ("i1", "d-i1")];
    assert_eq!(delta.id_map[&0], map(&pairs));
    assert_eq!(delta.nodes.upserted, ["d-g", "d-gt", "d-i1"]);
}

#[test]
fn pages_masters_and_parents_inside_the_source() {
    let mut state = load(small());
    let ops = [
        duplicate("p1", "c-", None, None),
        duplicate("m1", "c-", None, Some(0)),
        duplicate("g", "in-", Some("g"), None),
    ];
    let delta = same_acceptance(&mut state, &ops);
    assert_eq!(kids(&state, "lib"), ["c-m1", "m1", "m2"]);
    assert_eq!(kids(&state, "g"), ["gt", "i1", "in-g"]);
    assert_eq!(kids(&state, "in-g"), ["in-gt", "in-i1"]);
    let snapshot = state.to_snapshot();
    let node = |id: &str| snapshot.nodes.iter().find(|n| n.id == id).unwrap();
    assert_eq!(node("c-m1n").props["component"]["name"], "M1N");
    assert_eq!(node("c-i1").props["componentId"], "m1");
    assert_eq!(delta.id_map.keys().copied().collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(delta.id_map[&1].len(), 4);
}

#[test]
fn links_and_triggers_inside_the_copy_are_remapped() {
    let prefix = [
        update("f1", json!({"flowStart":"main"}), true),
        update("a", json!({"links":[{"to":"f2"}]}), true),
        update("f2", json!({"links":[{"to":"f1"}]}), true),
        update(
            "gt",
            json!({"animations":[{"name":"fade","on":"hover","triggerNodeId":"g",
                "duration":200,"keyframes":[{"opacity":0.5}]}]}),
            true,
        ),
    ];
    let mut state = base(&prefix);
    same_acceptance(&mut state, &[duplicate("p1", "c-", None, None)]);
    let snapshot = state.to_snapshot();
    let node = |id: &str| snapshot.nodes.iter().find(|n| n.id == id).unwrap();
    assert!(node("c-f1").props.get("flowStart").is_none());
    assert_eq!(node("c-a").props["links"][0]["to"], "f2");
    assert_eq!(node("c-gt").props["animations"][0]["triggerNodeId"], "c-g");
    let mut state = base(&prefix);
    same_acceptance(&mut state, &[duplicate("p2", "c-", None, None)]);
    let snapshot = state.to_snapshot();
    let copy = snapshot.nodes.iter().find(|n| n.id == "c-f2").unwrap();
    assert_eq!(copy.props["links"][0]["to"], "f1");
}

#[test]
fn every_error_matches_the_reference() {
    let taken = create("d-gt", NodeKind::Rectangle, "f2", json!({}));
    let note = Operation::CreateNote {
        id: "d-i1".into(),
        node_id: "f1".into(),
        text: "x".into(),
        author: None,
    };
    // `gt` triggers on `g`, which is no ancestor of a copy under `f2`.
    let hover = update(
        "gt",
        json!({"animations":[{"name":"fade","on":"hover","triggerNodeId":"g",
            "duration":200,"keyframes":[{"opacity":0.5}]}]}),
        true,
    );
    let long = "p".repeat(127);
    let cases: Vec<(Vec<Operation>, &str, Option<&str>)> = vec![
        (
            vec![duplicate("g", "", None, None)],
            "VALIDATION_FAILED",
            Some("prefix"),
        ),
        (
            vec![duplicate("g", "a b", None, None)],
            "VALIDATION_FAILED",
            Some("prefix"),
        ),
        (
            vec![duplicate("missing", "d-", None, None)],
            "VALIDATION_FAILED",
            Some("id"),
        ),
        (
            vec![duplicate("i1/m1t", "d-", None, None)],
            "INSTANCE_CHILD_READONLY",
            None,
        ),
        (
            vec![duplicate("g", "d-", Some("i1/m1n"), None)],
            "INSTANCE_CHILD_READONLY",
            None,
        ),
        (
            vec![duplicate("g", &long, None, None)],
            "VALIDATION_FAILED",
            Some("prefix"),
        ),
        (
            vec![taken, duplicate("g", "d-", None, None)],
            "VALIDATION_FAILED",
            Some("prefix"),
        ),
        (
            vec![note, duplicate("g", "d-", None, None)],
            "VALIDATION_FAILED",
            Some("prefix"),
        ),
        (
            vec![hover, duplicate("gt", "d-", Some("f2"), None)],
            "VALIDATION_FAILED",
            Some("parentId"),
        ),
        (
            vec![duplicate("g", "d-", Some("nowhere"), None)],
            "VALIDATION_FAILED",
            Some("parentId"),
        ),
        (
            vec![duplicate("g", "d-", Some("a"), None)],
            "VALIDATION_FAILED",
            Some("parentId"),
        ),
        (
            vec![duplicate("g", "d-", None, Some(9))],
            "VALIDATION_FAILED",
            Some("index"),
        ),
        (
            vec![duplicate("p1", "d-", Some("f1"), None)],
            "VALIDATION_FAILED",
            Some("parentId"),
        ),
    ];
    for (ops, code, field) in cases {
        let mut state = load(small());
        let error = same_rejection(&mut state, &ops);
        assert_eq!(error.code, code, "{ops:?}: {}", brief(&error));
        if field.is_some() {
            assert_eq!(error.field.as_deref(), field, "{ops:?}: {}", brief(&error));
        }
        assert_eq!(error.op_index, Some(ops.len() - 1), "{ops:?}");
    }
}

#[test]
fn copies_of_copies_stack_their_prefixes() {
    let mut state = load(small());
    let ops: Vec<Operation> = (0..5)
        .map(|i| duplicate("p1", &format!("c{i}-"), None, None))
        .collect();
    same_acceptance(&mut state, &ops);
    let delta = same_acceptance(&mut state, &[duplicate("c0-p1", "x", None, None)]);
    assert_eq!(delta.id_map[&0]["c0-gt"], "xc0-gt");
}

#[test]
fn a_copy_over_the_node_cap_fails_on_its_operation_before_any_create() {
    let snapshot = small();
    // Room for 8 more authored nodes: `a` (1) fits, then the page `p1` (8) does not.
    let limits = Limits {
        max_nodes: snapshot.nodes.len() + 8,
    };
    let mut state = ProjectState::from_snapshot_with(snapshot, limits).unwrap();
    let ops = [
        duplicate("a", "x-", None, None),
        duplicate("p1", "d-", None, None),
    ];
    let error = state.apply(&ops).expect_err("over the cap");
    assert_eq!(error.field.as_deref(), Some("nodes"), "{}", brief(&error));
    assert_eq!(error.op_index, Some(1));
    assert!(error
        .message
        .contains(&format!("exceeds {}", limits.max_nodes)));
    assert!(state.node("x-a").is_none());
}
