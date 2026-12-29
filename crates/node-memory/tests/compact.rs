//! Creating and deleting nodes with fresh ids does not grow a project without bound, and an
//! open view of it never costs a second copy: a batch that finds many dead ids leaves them
//! behind, and every node stays shared with the view.
mod support;

use fagent_node_memory::{
    Begin, HotProject, ManualClock, MemoryConfig, NodeMemory, ProjectHandle, Registry,
    RegistryConfig, Written,
};
use fagent_scene_input::{NodeKind, Operation, Snapshot};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use support::*;

const NODES: usize = 250;

/// Creates and deletes [`NODES`] nodes that never existed before.
fn churn(round: usize) -> Vec<Operation> {
    let ids: Vec<String> = (0..NODES).map(|i| format!("churn{round}_{i}")).collect();
    let creates = ids
        .iter()
        .map(|id| create(id, NodeKind::Rectangle, "p1", json!({})));
    creates.chain(ids.iter().map(|id| delete(id))).collect()
}

fn commit(project: &HotProject, revision: u64, ops: &[Operation]) {
    match project.begin(revision, ops).unwrap() {
        Begin::Ready(prepared) => drop(prepared.commit()),
        Begin::Stale => panic!("stale"),
    }
}

/// [`small`] with every index in use: links, notes, tokens and references to them.
fn full() -> Snapshot {
    let mut snapshot = small();
    let node = snapshot.nodes.iter_mut().find(|n| n.id == "a").unwrap();
    node.props = json!({"links":[{"on":"click","action":"navigate","to":"f2"}],
        "fill":{"tokenId":"ink"}});
    snapshot.tokens = serde_json::from_value(json!([
        {"id":"ink","name":"Ink","type":"color","value":"#000000"}
    ]))
    .unwrap();
    snapshot.notes = serde_json::from_value(json!([
        {"id":"note","nodeId":"a","text":"T"}
    ]))
    .unwrap();
    snapshot
}

fn handle(snapshot: Snapshot) -> Arc<ProjectHandle> {
    let config = RegistryConfig {
        ttl: Duration::from_secs(60),
        budget_bytes: usize::MAX,
    };
    let registry = Registry::new(config, Arc::new(ManualClock::default()));
    registry.load(snapshot).unwrap().0
}

/// A tab stays open for hours while an agent works.
#[test]
fn churn_under_a_held_view_neither_grows_nor_reloads_the_project() {
    let clock = Arc::new(ManualClock::default());
    let memory = NodeMemory::new(MemoryConfig::default(), clock.clone());
    let hot = memory.load(small()).unwrap();
    let (load, empty) = (hot.load_id(), hot.estimated_bytes());
    let mut held = hot.view();
    let mut most = 0;
    for round in 0..200 {
        let revision = held.metadata().revision;
        commit(&hot, revision, &churn(round));
        let next = hot.view();
        for id in ["a", "i1", "m1"] {
            let same = std::ptr::eq(held.node(id).unwrap(), next.node(id).unwrap());
            assert!(same, "{id} was copied in round {round}");
        }
        held = next;
        most = most.max(hot.estimated_bytes());
        clock.advance(Duration::from_secs(60));
        assert!(memory.maybe_expire().is_empty(), "dropped in {round}");
    }
    assert_eq!(
        memory.resident("proj"),
        Some(load),
        "the same load all along"
    );
    // 50,000 ids went through it; it never keeps the names of more than about 4,400.
    let grown = most - empty;
    assert!(grown < 6_000 * 100, "grew by {grown} bytes");
}

#[test]
fn a_compacted_project_is_the_same_project() {
    let handle = handle(full());
    handle
        .apply(&[update("a", json!({"name":"A"}), true), reorder("b", 3)])
        .unwrap();
    let before = handle.read_view();
    let (indexes, fresh) = (handle.read().index_dump(), handle.estimated_bytes());
    let mut round = 0;
    let mut last = 0;
    while handle.estimated_bytes() > last {
        last = handle.estimated_bytes();
        handle.apply(&churn(round)).unwrap();
        round += 1;
        assert!(round < 100, "never compacted");
    }
    assert!(round > 10, "compacted after only {round} batches");
    let state = handle.read();
    if let Some(difference) = difference(&state.index_dump(), &indexes) {
        panic!("compaction changed an index: {difference}");
    }
    assert_rebuild_matches(&state);
    let names = handle.estimated_bytes() - fresh;
    assert!(names < 2 * NODES * 100, "kept {names} bytes of names");
    // What was written since the load is still known, on the same scale.
    assert_eq!(state.loaded_revision(), 1);
    assert_eq!(state.writes("a"), [(Written::Prop("name"), 2)]);
    assert_eq!(state.placement_revision("b"), Some(2));
    // The view from before reads as it did.
    assert_eq!(before.metadata().revision, 2);
    let next = handle.read_view();
    assert!(std::ptr::eq(
        before.node("a").unwrap(),
        next.node("a").unwrap()
    ));
}

/// The compaction of a batch that is then refused or dropped changes nothing to see.
#[test]
fn a_discarded_batch_on_a_sparse_project_leaves_it_as_it_was() {
    let handle = handle(full());
    let mut round = 0;
    while round * NODES < 4096 + 2 * 18 {
        handle.apply(&churn(round)).unwrap();
        round += 1;
    }
    let published = handle.read_view();
    let sparse = handle.estimated_bytes();
    assert!(handle.begin(&[delete("missing")]).is_err());
    assert!(handle.estimated_bytes() < sparse, "compacted");
    let compact = observe(&handle.read());
    drop(handle.begin(&churn(round)).unwrap());
    assert_unchanged(&handle.read(), &compact);
    assert!(
        Arc::ptr_eq(&published, &handle.read_view()),
        "still published"
    );
    assert_rebuild_matches(&handle.read());
    let revision = handle.apply(&churn(round)).unwrap().revision;
    assert_eq!(handle.read_view().metadata().revision, revision);
}
