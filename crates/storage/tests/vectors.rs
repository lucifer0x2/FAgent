//! Vectors (Task 61, AC 4) in what storage keeps: rows, history, duplicates, past revisions and
//! bundles carry them like any node, in SQLite and in PostgreSQL. The path data stays as written.
mod postgres_support;
use fagent_storage::*;
use serde_json::{json, Value};

const LENS: &str = "m21 21-4-4M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0";

fn apply(p: &ProjectHandle, revision: u64, operations: Value) -> BatchResult {
    let request = BatchRequest {
        project_id: p.id().into(),
        expected_revision: Some(revision),
        strict: false,
        idempotency_key: format!("batch-{revision}"),
        operations: serde_json::from_value(operations).unwrap(),
    };
    p.apply_batch(request).unwrap()
}

fn entries() -> Value {
    json!([{"d":LENS,"fill":"none","stroke":{"width":1.5}},
        {"d":"M4,4h16","fill":{"tokenId":"ink"},"stroke":"none","fillRule":"evenodd","opacity":0.4}])
}

/// Creates, copies, edits and deletes vectors; returns the snapshot of every revision.
fn write(p: &ProjectHandle) -> Vec<Snapshot> {
    let mut saved = vec![p.snapshot().unwrap()];
    let mut commit = |operations: Value| {
        let result = apply(p, saved.len() as u64 - 1, operations);
        assert_eq!(result.committed_revision, saved.len() as u64);
        saved.push(p.snapshot().unwrap());
    };
    let icon = json!({"path":LENS,"viewBox":[0,-960,960,960.5],"fillRule":"evenodd",
        "stroke":{"color":{"tokenId":"ink"},"width":2,"cap":"butt","dash":[4,2]},
        "states":{"hover":{"stroke":{"color":"#2563EB"}}}});
    commit(json!([
        {"op":"upsert_token","token":{"id":"ink","name":"Ink","type":"color",
            "value":{"default":"#111827","themes":{"night":"#EEF2FF"}}}},
        {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
        {"op":"create_node","id":"bar","kind":"frame","parentId":"page",
            "props":{"width":390,"height":56}},
        {"op":"create_node","id":"icon","kind":"vector","parentId":"bar","props":icon},
    ]));
    commit(json!([{"op":"duplicate_subtree","id":"icon","prefix":"n-"}]));
    commit(json!([{"op":"update_node","id":"icon","props":{"path":entries()}}]));
    commit(json!([{"op":"update_node","id":"n-icon","merge":true,
        "props":{"stroke":{"dash":null,"width":3},"states":null}}]));
    commit(json!([{"op":"delete_subtree","id":"icon"}]));
    saved
}

fn node<'a>(s: &'a Snapshot, id: &str) -> &'a Node {
    s.nodes.iter().find(|n| n.id == id).unwrap()
}

fn check(p: &ProjectHandle, saved: &[Snapshot]) {
    for (revision, snapshot) in saved.iter().enumerate().skip(1) {
        let past = p.revision_snapshot(revision as u64).unwrap();
        assert_eq!(
            past,
            RevisionSnapshot::Ready(snapshot.clone()),
            "{revision}"
        );
    }
    let [_, made, copied, edited, merged, last] = saved else {
        panic!("{} revisions", saved.len());
    };
    assert_eq!(node(made, "icon").kind, NodeKind::Vector);
    assert_eq!(node(made, "icon").props["path"], LENS);
    assert_eq!(node(copied, "n-icon").props, node(made, "icon").props);
    assert_eq!(node(edited, "icon").props["path"], entries());
    let stroke = json!({"color":{"tokenId":"ink"},"width":3,"cap":"butt"});
    assert_eq!(node(merged, "n-icon").props["stroke"], stroke);
    assert!(!last.nodes.iter().any(|n| n.id == "icon"));
}

#[test]
fn sqlite_keeps_vectors_through_history_and_bundles() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open(temp.path()).unwrap();
    let project = store.create_project("icons", "Icons").unwrap();
    let storage = Storage::from(store.clone());
    let p = storage.open_project(project.id()).unwrap();
    let saved = write(&p);
    check(&p, &saved);
    let last = saved.last().unwrap();
    let bundle = project.export_bundle().unwrap();
    let copy = store
        .import_bundle("copy", &bundle.bytes)
        .unwrap()
        .snapshot();
    let copy = copy.unwrap();
    assert_eq!((&copy.nodes, &copy.tokens), (&last.nodes, &last.tokens));
    // The next process reads the same from the rows.
    let id = p.id().to_owned();
    drop((p, project, storage, store));
    let again = Storage::from(Store::open(temp.path()).unwrap());
    check(&again.open_project(&id).unwrap(), &saved);
}

#[test]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
fn postgres_keeps_vectors_through_history() {
    let (_backend, storage) = postgres_support::setup();
    let p = postgres_support::project(&storage, "icons");
    let saved = write(&p);
    check(&p, &saved);
    // A backend of its own starts with an empty node memory.
    let cold = Storage::from_shared(std::sync::Arc::new(postgres_support::backend()));
    let p = cold.open_project(p.id()).unwrap();
    check(&p, &saved);
    // The same writes give the same rows in both engines.
    let temp = tempfile::tempdir().unwrap();
    let sqlite = Storage::from(Store::open(temp.path()).unwrap());
    let sqlite = write(&sqlite.create_project("icons", "Icons").unwrap());
    for (a, b) in saved.into_iter().zip(sqlite) {
        assert_eq!(
            postgres_support::normalized(a),
            postgres_support::normalized(b)
        );
    }
    // A mistake writes nothing here either.
    let bad = json!([{"op":"update_node","id":"n-icon","props":{"path":"M0 0L5 5#junk"}}]);
    let request = BatchRequest {
        project_id: p.id().into(),
        expected_revision: None,
        strict: false,
        idempotency_key: "bad".into(),
        operations: serde_json::from_value(bad).unwrap(),
    };
    let error = p.apply_batch(request).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("props.path"));
    assert_eq!(p.snapshot().unwrap().revision, 5);
}
