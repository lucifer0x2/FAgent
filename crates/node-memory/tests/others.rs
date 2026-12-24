//! The other failures a rejection carries (`NodeErrorContext::others`): each belongs to an
//! operation that fails the same way whether or not the first failure is fixed, and none is
//! a consequence of another.
mod support;

use fagent_node_memory::Operation;
use fagent_scene_input::validate::{missing_reference, reference_keys, Candidate};
use fagent_scene_input::{NodeKind, StorageError, MAX_FAILURES};
use serde_json::json;
use std::collections::BTreeSet;
use support::random_ops::Gen;
use support::scenario::{base, style, token};
use support::*;

/// The operation index and message of the first failure, then of the others.
fn failures(prefix: &[Operation], ops: &[Operation]) -> Vec<(Option<usize>, String)> {
    let mut state = base(prefix);
    let before = observe(&state);
    let mut first = state.apply(ops).expect_err("rejected");
    assert_unchanged(&state, &before);
    let others = first.node.as_mut().map(|n| std::mem::take(&mut n.others));
    std::iter::once(first)
        .chain(others.unwrap_or_default())
        .map(|e| (e.op_index, e.message))
        .collect()
}

/// The operation indexes only.
fn indexes(ops: &[Operation]) -> Vec<usize> {
    let failures = failures(&[], ops).into_iter();
    failures.map(|(index, _)| index.expect("index")).collect()
}

fn rect(id: &str, parent: &str, props: serde_json::Value) -> Operation {
    create(id, NodeKind::Rectangle, parent, props)
}

#[test]
fn independent_failures_come_in_operation_order() {
    let ops = [
        rect("r1", "f1", json!({"opacity": 2})),
        rect("r2", "f1", json!({"width": 10})),
        update("c", json!({"fontSize": 0}), false),
        rect("r3", "gone", json!({})),
        token("t", "color", json!("#12")),
        style("s", "fill", json!({"tokenId": "nope"})),
        update("missing", json!({"x": 1}), false),
    ];
    assert_eq!(indexes(&ops), [0, 2, 3, 4, 5, 6]);
}

#[test]
fn consequences_are_left_out() {
    let bad = json!({"opacity": 2});
    let group = |id: &str, parent: &str, props| create(id, NodeKind::Group, parent, props);
    // Children of a node that failed, and edits of it and of what it holds.
    let ops = [
        group("g1", "f1", bad.clone()),
        group("g2", "g1", json!({})),
        rect("r", "g2", json!({})),
        update("g1", json!({"x": 1}), false),
        reparent("a", "g1"),
    ];
    assert_eq!(indexes(&ops), [0]);
    // A token or style that failed, directly and through a style and an alias; its theme.
    let ops = [
        token("ink", "color", json!("red")),
        style("body", "fill", json!({"tokenId": "ink"})),
        token("alias", "color", json!({"aliasId": "ink"})),
        rect("r1", "f1", json!({"styleId": "body"})),
        rect("r2", "f1", json!({"fill": {"tokenId": "alias"}})),
        group("r4", "f1", json!({"theme": "dark"})),
    ];
    assert_eq!(indexes(&ops), [0]);
    // Sibling counts after a failed create, a reused ID after a failed delete, an ID the
    // failed copy would have made.
    let ops = [
        rect("r1", "f1", bad.clone()),
        reorder("a", 5),
        delete("m1"),
        create("m1t", NodeKind::Group, "f1", json!({})),
        duplicate("gone", "copy-", None, None),
        update("copy-g", json!({"x": 1}), false),
    ];
    assert_eq!(indexes(&ops), [0, 2, 4]);
    // An instance of a master whose descendant failed.
    let ops = [
        rect("m2r", "m2", bad),
        create(
            "i3",
            NodeKind::Instance,
            "f1",
            json!({"componentId": "m2", "opacity": 3}),
        ),
    ];
    assert_eq!(indexes(&ops), [0]);
}

#[test]
fn a_missing_reference_counts_once_and_even_in_dependent_operations() {
    let color = |id: &str| json!({"fill": {"tokenId": id}});
    let ops = [
        create("g1", NodeKind::Group, "f1", json!({"opacity": 2})),
        rect("r1", "g1", color("inkk")),
        rect("r2", "g1", color("inkk")),
        rect("r3", "f1", color("inkk")),
        rect(
            "r4",
            "f1",
            json!({"styleId": "bodyy", "fill": {"tokenId": "other"}}),
        ),
    ];
    let ink = token("ink", "color", json!("#000"));
    let found = failures(&[ink], &ops);
    let at: Vec<_> = found.iter().map(|(index, _)| index.unwrap()).collect();
    assert_eq!(at, [0, 1, 4, 4], "{found:?}");
    assert!(found[1].1.contains("`inkk`") && found[1].1.contains("did you mean `ink`?"));
    // An override's reference is checked at the end of the batch, without an index.
    let instance = |id: &str, token: &str| {
        let overrides = json!({"m1t": {"fill": {"tokenId": token}}});
        let props = json!({"componentId": "m1", "overrides": overrides});
        create(id, NodeKind::Instance, "f1", props)
    };
    let ops = [
        instance("i3", "one"),
        instance("i4", "two"),
        instance("i5", "one"),
    ];
    let found = failures(&[], &ops);
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!((found[0].0, found[1].0), (None, Some(1)));
    assert!(found[1].1.contains("`two`"));
}

#[test]
fn a_font_family_is_missing_once() {
    let text = |id: &str| {
        let props = json!({"text": "T", "fontFamily": "Inter", "fontSize": 12, "lineHeight": 16});
        create(id, NodeKind::Text, "f1", props)
    };
    assert_eq!(indexes(&[text("t1"), text("t3"), text("t4")]), [0]);
}

#[test]
fn others_are_bounded() {
    let ops: Vec<_> = (0..30)
        .map(|i| rect(&format!("r{i}"), "f1", json!({"opacity": 2})))
        .collect();
    let found = indexes(&ops);
    assert_eq!(found, (0..=MAX_FAILURES).collect::<Vec<_>>());
}

/// A valid operation in the place of a failed one: the same thing written, plainly.
fn repaired(op: &Operation) -> Option<Operation> {
    Some(match op {
        Operation::CreateNode {
            id,
            kind,
            parent_id,
            ..
        } => {
            let props = match kind {
                NodeKind::Page | NodeKind::Group | NodeKind::Rectangle => json!({}),
                NodeKind::Frame => json!({"width": 10, "height": 10}),
                NodeKind::Text => text("T"),
                _ => json!({"componentId": "m1"}),
            };
            new(id, kind.clone(), parent_id.as_deref(), props)
        }
        Operation::UpsertToken { token: t } => token(&t.id, "color", json!("#123")),
        Operation::UpsertStyle { style: s } => style(&s.id, "fill", json!("#123")),
        _ => return None,
    })
}

/// Applies `ops` to the reference, skipping the ones that fail. Returns each failure, and
/// each reference an operation writes to something that does not exist.
fn reference(mut candidate: Candidate, ops: &[Operation]) -> Vec<(usize, StorageError)> {
    let mut found = Vec::new();
    for (index, op) in ops.iter().enumerate() {
        let saved = candidate.clone();
        if let Err(error) = candidate.apply(op, &mut BTreeSet::new()) {
            candidate = saved;
            found.push((index, error));
        }
        let keys = match op {
            Operation::CreateNode { props, .. } => reference_keys(props),
            Operation::UpdateNode { props, .. } => reference_keys(props),
            Operation::UpsertToken { token } => reference_keys(&token.value),
            Operation::UpsertStyle { style } => reference_keys(&style.value),
            _ => BTreeSet::new(),
        };
        let missing = keys.iter().filter_map(|k| missing_reference(&candidate, k));
        found.extend(missing.map(|e| (index, e)));
    }
    found
}

/// Random batches: a reported failure also fails on the reference, and still does after the
/// first one is dropped or written validly.
#[test]
fn random_others_hold_whatever_becomes_of_the_first_failure() {
    let (mut told, mut repairs) = (0, 0);
    for seed in 1..=6 {
        let mut rng = Rng::new(seed);
        let mut gen = Gen {
            rng: &mut rng,
            counter: 0,
            extended: true,
            invalid: true,
            cases: seed % 2 == 0,
        };
        let mut state = load(small());
        for round in 0..200 {
            let snapshot = state.to_snapshot();
            // Two batches in one, so that more than one operation fails.
            let mut ops = gen.batch(&snapshot);
            ops.extend(gen.batch(&snapshot));
            let Err(first) = state.apply(&ops) else {
                continue;
            };
            let (Some(index), Some(node)) = (first.op_index, &first.node) else {
                continue;
            };
            let mut variants = vec![ops.clone()];
            variants.extend(repaired(&ops[index]).map(|op| {
                repairs += usize::from(!node.others.is_empty());
                let mut ops = ops.clone();
                ops[index] = op;
                ops
            }));
            for (repaired, ops) in variants.into_iter().enumerate() {
                let expected = reference(Candidate::from_snapshot(&snapshot), &ops);
                for other in &node.others {
                    // A second fault of the operation that was just replaced.
                    if repaired > 0 && other.op_index == Some(index) {
                        continue;
                    }
                    let holds = expected.iter().any(|(at, e)| {
                        other.op_index == Some(*at)
                            && other.code == e.code
                            && other.field == e.field
                    });
                    assert!(
                        holds,
                        "seed {seed} round {round}: {other} at {:?} after {first} at {index}",
                        other.op_index
                    );
                }
            }
            told += node.others.len();
        }
    }
    eprintln!("{told} other failures, {repairs} batches with a repaired first operation");
    assert!(told > 100 && repairs > 20, "{told} {repairs}");
}
