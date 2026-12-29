//! What a rejected batch costs: finding its other failures reads the project a few times at
//! most, whatever the batch holds. Every case took far longer than the bound allows, up to
//! many minutes, when each failure read the project again.
mod support;

use fagent_node_memory::{Operation, ProjectState};
use fagent_scene_input::{NodeKind, Snapshot, MAX_FAILURES};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use support::scenario::token;
use support::*;

const NODES: usize = 20_000;

/// Page `big` with a master `used`, by `user` on another page, and enough groups to make a walk
/// over the project count; 4,000 tokens with long IDs that differ only at the end.
fn large() -> ProjectState {
    let mut snapshot: Snapshot = small();
    let template = snapshot.nodes[0].clone();
    let mut add = |id: String, kind, parent: Option<&str>, sort_key: usize, props: Value| {
        let mut node = template.clone();
        node.id = id;
        node.kind = kind;
        node.parent_id = parent.map(Into::into);
        node.sort_key = sort_key as i64;
        node.props = props;
        snapshot.nodes.push(node);
    };
    add("big".into(), NodeKind::Page, None, 9, json!({}));
    let size = json!({"width":10,"height":10,"component":{"name":"Used"}});
    add("used".into(), NodeKind::Frame, Some("big"), 0, size);
    let props = json!({"componentId":"used"});
    add("user".into(), NodeKind::Instance, Some("f1"), 9, props);
    for i in 1..NODES {
        let id = format!("group-{i}");
        add(id, NodeKind::Group, Some("big"), i, json!({}));
    }
    let mut state = load(snapshot);
    for part in 0..8 {
        let ids = (0..500).map(|i| format!("{}{:04}", "color-".repeat(18), part * 500 + i));
        let ops: Vec<_> = ids.map(|id| token(&id, "color", json!("#000"))).collect();
        state.apply(&ops).expect("tokens");
    }
    state
}

fn rect(i: usize, fill: Value) -> Operation {
    let props = json!({ "fill": fill });
    create(&format!("r{i}"), NodeKind::Rectangle, "f1", props)
}

#[test]
fn a_rejected_batch_reads_the_project_a_few_times_only() {
    let mut state = large();
    let missing = |kind: &str| -> Vec<Value> {
        let ids = (0..5_000).map(|i| json!({ kind: format!("{}x{i}", "color-".repeat(18)) }));
        ids.collect()
    };
    let bad = || create("bad", NodeKind::Group, "f1", json!({"opacity": 2}));
    let overrides = |i: usize| {
        let stroke = json!({"m1t":{"stroke":missing("tokenId")}});
        let props = json!({"componentId":"m1","overrides":stroke});
        create(&format!("i{i}"), NodeKind::Instance, "f1", props)
    };
    let cases: [(&str, Vec<Operation>, usize); 7] = [
        // Properties a node takes, and one it does not.
        ("tokens", vec![rect(0, json!(missing("tokenId")))], 9),
        (
            "unknown property",
            vec![update("a", json!({"bogus": missing("componentId")}), false)],
            1,
        ),
        ("overrides", vec![bad(), overrides(0), overrides(1)], 9),
        (
            "one token",
            (0..500)
                .map(|i| rect(i, json!({"tokenId":"color-color-x"})))
                .collect(),
            1,
        ),
        (
            "one component",
            (0..500)
                .map(|i| {
                    let props = json!({"componentId":"nope"});
                    create(&format!("i{i}"), NodeKind::Instance, "f1", props)
                })
                .collect(),
            1,
        ),
        ("deletes", (0..500).map(|_| delete("big")).collect(), 1),
        (
            "copies",
            (0..500)
                .map(|i| duplicate("big", &format!("c{i}-"), None, None))
                .collect(),
            1,
        ),
    ];
    for (name, ops, told) in cases {
        let started = Instant::now();
        let error = state.apply(&ops).expect_err(name);
        let took = started.elapsed();
        let others = error.node.map_or(0, |node| node.others.len());
        assert_eq!(1 + others, told, "{name}");
        assert!(told <= 1 + MAX_FAILURES);
        assert!(took < Duration::from_secs(9), "{name}: {took:?}");
    }
}

/// Every write to a token copied the map of all of them when each operation had a clone of its
/// own to go back to.
#[test]
fn a_rejected_batch_of_token_writes_costs_a_few_times_the_accepted_one() {
    let state = large();
    let id = |i: usize| format!("{}{i:04}", "color-".repeat(18));
    let mut ops: Vec<_> = (0..500)
        .map(|i| token(&id(i), "color", json!("#111")))
        .collect();
    let time = |ops: &[Operation], accepted: bool| {
        // The fastest of a few: other work on the machine only adds.
        let times = (0..3).map(|_| {
            let mut state = state.clone();
            let started = Instant::now();
            assert_eq!(state.apply(ops).is_ok(), accepted);
            started.elapsed()
        });
        times.min().expect("a time")
    };
    let accepted = time(&ops, true);
    ops.push(rect(0, json!("red")));
    let rejected = time(&ops, false);
    assert!(rejected < accepted * 15, "{rejected:?} for {accepted:?}");
}
