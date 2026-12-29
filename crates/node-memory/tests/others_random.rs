//! Random batches against the reference `Candidate`: every other failure a rejection carries
//! is still one after any of the failing operations is dropped or written validly.
mod support;

use fagent_node_memory::Operation;
use fagent_scene_input::validate::{
    is_missing, missing_reference, reference_keys, structural::missing_node, Candidate,
};
use fagent_scene_input::{Node, NodeKind, Snapshot, StorageError};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use support::random_ops::Gen;
use support::random_restructure::{nested, note, restructure};
use support::scenario::{style, token};
use support::*;

/// Valid operations in the place of a failed one: the same thing written, plainly. The
/// overrides of an instance stay when `keep` is set.
fn repaired(op: &Operation, keep: bool, error: Option<&StorageError>) -> Vec<Operation> {
    let overrides = |props: &Value| match props.get("overrides").filter(|_| keep) {
        Some(overrides) => json!({ "overrides": overrides }),
        None => json!({}),
    };
    vec![match op {
        Operation::CreateNode {
            id,
            kind,
            parent_id,
            props,
            ..
        } => {
            let props = match kind {
                NodeKind::Page | NodeKind::Group | NodeKind::Rectangle => json!({}),
                NodeKind::Frame => json!({"width": 10, "height": 10}),
                NodeKind::Text => text("T"),
                _ => {
                    let mut props = overrides(props);
                    props["componentId"] = json!("m1");
                    props
                }
            };
            new(id, kind.clone(), parent_id.as_deref(), props)
        }
        Operation::UpdateNode { id, props, merge } => update(id, overrides(props), *merge),
        Operation::ReparentNode { id, parent_id, .. } => reparent(id, parent_id),
        Operation::DeleteSubtree { id } => {
            // What uses it shows something else first.
            let users = error.and_then(|e| e.node.as_ref()?.instance_ids.as_ref());
            let other = json!({"componentId": "other"});
            let users = users.into_iter().flatten();
            let users = users.map(|id| update(id, other.clone(), true));
            return users.chain([delete(id)]).collect();
        }
        Operation::UpsertToken { token: t } => token(&t.id, "color", json!("#123")),
        Operation::UpsertStyle { style: s } => style(&s.id, "fill", json!("#123")),
        Operation::CreateNote { id, node_id, .. } => note(id, node_id, "hi"),
        _ => return Vec::new(),
    }]
}

/// The same operation without what the generators add to make it fail.
fn corrected(op: &Operation) -> Vec<Operation> {
    let mut op = op.clone();
    if let Operation::CreateNode { props, .. } | Operation::UpdateNode { props, .. } = &mut op {
        if let Some(props) = props.as_object_mut() {
            props.retain(|key, _| !["opacity", "bogus"].contains(&key.as_str()));
        }
    }
    vec![op]
}

fn props(op: &Operation) -> Option<&Value> {
    match op {
        Operation::CreateNode { props, .. } | Operation::UpdateNode { props, .. } => Some(props),
        Operation::UpsertToken { token } => Some(&token.value),
        Operation::UpsertStyle { style } => Some(&style.value),
        _ => None,
    }
}

/// The keys `op` writes in overrides, and the others.
fn keys(op: &Operation) -> (BTreeSet<String>, BTreeSet<String>) {
    let Some(value) = props(op) else {
        return Default::default();
    };
    let mut own = value.clone();
    let overrides = own.as_object_mut().and_then(|own| own.remove("overrides"));
    let overrides = overrides.as_ref().map(reference_keys).unwrap_or_default();
    (overrides, reference_keys(&own))
}

/// The nodes `op` needs: one that does not exist is told whatever else is wrong with it.
fn named(op: &Operation) -> Vec<&str> {
    match op {
        Operation::CreateNode { parent_id, .. } => parent_id.iter().map(String::as_str).collect(),
        Operation::ReparentNode { id, parent_id, .. } => vec![id, parent_id],
        Operation::DuplicateSubtree { id, parent_id, .. } => {
            let parent = parent_id.iter().map(String::as_str);
            parent.chain([id.as_str()]).collect()
        }
        Operation::UpdateNode { id, .. }
        | Operation::ReorderNode { id, .. }
        | Operation::DeleteSubtree { id } => vec![id],
        _ => Vec::new(),
    }
}

/// Applies `ops` to the reference, skipping the ones that fail. Returns each failure with each
/// reference an operation writes to something that does not exist, each node it needs that
/// does not, and the end state.
fn reference(
    snapshot: &Snapshot,
    ops: &[Vec<Operation>],
) -> (Vec<(usize, StorageError)>, Candidate) {
    let mut candidate = Candidate::from_snapshot(snapshot);
    let mut found = Vec::new();
    let ops = ops.iter().enumerate();
    for (index, op) in ops.flat_map(|(index, ops)| ops.iter().map(move |op| (index, op))) {
        let saved = candidate.clone();
        if let Err(error) = candidate.apply(op, &mut BTreeSet::new()) {
            candidate = saved;
            found.push((index, error));
            let nodes = named(op).into_iter();
            let missing = nodes.filter(|id| !candidate.nodes.contains_key(*id));
            found.extend(missing.map(|id| (index, missing_node(id))));
        }
        let (_, keys) = keys(op);
        let missing = keys
            .iter()
            .filter_map(|k| missing_reference(&candidate, k, &[]));
        found.extend(missing.map(|e| (index, e)));
    }
    (found, candidate)
}

/// Whether node `id` holds `key` in its overrides at the end, and nothing provides it.
fn held(end: &Candidate, op: &Operation, key: &str) -> bool {
    let (Operation::CreateNode { id, .. } | Operation::UpdateNode { id, .. }) = op else {
        return false;
    };
    let overrides = end.nodes.get(id).and_then(|n| n.props.get("overrides"));
    overrides.is_some_and(|o| reference_keys(o).contains(key)) && is_missing(end, key)
}

/// `op` on an instance of its own, written into `end` without a check.
fn anew(op: &Operation, end: &mut Candidate) -> Operation {
    let node = Node {
        id: "anew".into(),
        kind: NodeKind::Instance,
        parent_id: None,
        sort_key: 0,
        props: props(op).cloned().unwrap_or_default(),
    };
    let op = update(&node.id, node.props.clone(), false);
    end.nodes.insert(node.id.clone(), node);
    op
}

fn missing(error: &StorageError) -> Option<&str> {
    error.node.as_ref()?.missing.as_deref()
}

/// Tokens `v0`… written well and badly, instances whose overrides name them before or after,
/// edits of those, copies and edits of copies.
fn overrides(rng: &mut Rng, n: usize) -> Operation {
    let name = format!("v{}", rng.below(4));
    let node = format!("o{}", rng.below(4));
    let fill = json!({"m1t": {"fill": {"tokenId": name}}});
    let more = [
        json!({}),
        json!({"opacity": 2}),
        json!({"name": "N"}),
        json!({"bogus": 1}),
    ];
    let mut props = more[rng.below(4)].clone();
    match rng.below(12) {
        0 => token(&name, "color", json!("#000")),
        1 => token(&name, "color", json!("#12")),
        2 => token(
            &name,
            "color",
            json!({"aliasId": format!("v{}", rng.below(4))}),
        ),
        3..=5 => {
            props["componentId"] = json!("m1");
            props["overrides"] = fill;
            create(&node, NodeKind::Instance, "g", props)
        }
        6 | 7 => {
            props["overrides"] = fill;
            update(&node, props, rng.chance(50))
        }
        8 => update(&node, props, true),
        9 => duplicate("g", &format!("q{n}-"), None, None),
        10 => update(&format!("q{}-{node}", rng.below(12)), props, true),
        _ => delete(&node),
    }
}

/// `SEEDS=7..300` tries others than the test does by itself.
fn seeds() -> std::ops::Range<u64> {
    let Ok(range) = std::env::var("SEEDS") else {
        return 1..7;
    };
    let (from, to) = range.split_once("..").expect("SEEDS=from..to");
    from.parse().unwrap()..to.parse().unwrap()
}

#[test]
fn others_hold_whatever_becomes_of_the_failing_operations() {
    let (mut told, mut repairs, mut late) = (0, 0, 0);
    for seed in seeds() {
        let mut rng = Rng::new(seed);
        let mut gen = Gen {
            rng: &mut rng,
            counter: 0,
            extended: true,
            invalid: true,
            cases: seed % 2 == 0,
            vectors: seed % 3 == 0,
            icons: seed % 2 == 1,
        };
        let mut state = load(small());
        let size = json!({"width": 10, "height": 10, "component": {"name": "Other"}});
        let other = create("other", NodeKind::Frame, "lib", size);
        state.apply(&[nested(), other]).expect("masters");
        for round in 0..100 {
            let snapshot = state.to_snapshot();
            // Several batches in one, so that more than one operation fails.
            let mut ops = gen.batch(&snapshot);
            ops.extend(gen.batch(&snapshot));
            for n in 0..gen.rng.below(12) {
                let at = gen.rng.below(ops.len() + 1);
                ops.insert(at, overrides(gen.rng, n));
            }
            for _ in 0..gen.rng.below(3) {
                gen.counter += 1;
                let mut at = 0;
                for op in restructure(gen.rng, &snapshot, gen.counter) {
                    at += gen.rng.below(ops.len() + 1 - at);
                    ops.insert(at, op);
                    at += 1;
                }
            }
            let Err(first) = state.apply(&ops) else {
                continue;
            };
            let Some(node) = &first.node else { continue };
            let all: Vec<_> = ops.iter().map(|op| vec![op.clone()]).collect();
            // What the instances of a deleted component can show instead ([`repaired`]).
            let other = !ops.iter().any(|op| named(op).contains(&"other"));
            let failures = reference(&snapshot, &all).0;
            let failing: BTreeSet<usize> = (failures.iter().map(|(index, _)| *index))
                .chain(first.op_index)
                .collect();
            for variant in 0..5 {
                let mut ops = all.clone();
                let mut replaced = BTreeSet::new();
                for &index in failing.iter().filter(|_| variant > 0) {
                    let choice = gen.rng.below(4);
                    if choice > 0 {
                        replaced.insert(index);
                    }
                    let op = &all[index][0];
                    let mut failures = failures.iter().filter(|(at, _)| *at == index);
                    ops[index] = match choice {
                        0 => continue,
                        1 => Vec::new(),
                        2 => corrected(op),
                        _ if !other && matches!(op, Operation::DeleteSubtree { .. }) => Vec::new(),
                        _ => repaired(op, false, failures.next().map(|(_, error)| error)),
                    };
                    repairs += usize::from(!ops[index].is_empty());
                }
                let (expected, end) = reference(&snapshot, &ops);
                for other in &node.others {
                    let index = other.op_index.expect("index");
                    let original = &all[index][0];
                    let holds = if replaced.contains(&index) {
                        true
                    } else {
                        expected.iter().any(|(at, e)| {
                            let same = (&other.code, &other.field) == (&e.code, &e.field);
                            index == *at
                                && missing(other) == missing(e)
                                && (same || missing(e).is_some())
                        }) || missing(other).is_some_and(|key| {
                            // Written by an operation that fails for something else: corrected,
                            // it writes the same overrides.
                            late += 1;
                            let written = keys(original).0.contains(key);
                            let mut ops = ops.clone();
                            if failing.contains(&index) {
                                ops[index] = repaired(original, true, None);
                            }
                            let (failures, mut corrected) = reference(&snapshot, &ops);
                            let mut op = original.clone();
                            if failures.iter().any(|(at, _)| *at == index) {
                                // Its ID, its parent or its master is wrong too.
                                op = anew(&op, &mut corrected);
                            }
                            written && (held(&end, original, key) || held(&corrected, &op, key))
                        })
                    };
                    assert!(
                        holds,
                        "seed {seed} round {round} variant {variant}: {other} at {index} {:?} after {first} at {:?}\n{ops:#?}",
                        missing(other), first.op_index
                    );
                }
            }
            told += node.others.len();
        }
    }
    eprintln!("{told} other failures, {repairs} repaired operations, {late} late references");
    assert!(
        told > 100 && repairs > 20 && late > 20,
        "{told} {repairs} {late}"
    );
}
