//! Task 39 (FB-16/FB-48): past revisions rebuilt from per-commit before-images (SQLite).
mod bundle_support;
mod past_support;
use fagent_storage::*;
use past_support::{check_all, run};
use rusqlite::Connection;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

fn open(root: &Path) -> (Storage, Arc<ProjectHandle>) {
    let storage = Storage::from(Store::open(root).unwrap());
    let project = storage.create_project("fixture", "Fixture").unwrap();
    (storage, project)
}

fn batch(p: &ProjectHandle, revision: u64, key: &str, ops: serde_json::Value) -> BatchRequest {
    BatchRequest {
        project_id: p.id().into(),
        expected_revision: Some(revision),
        strict: false,
        idempotency_key: key.into(),
        operations: serde_json::from_value(ops).unwrap(),
    }
}

fn rename(p: &ProjectHandle, revision: u64, name: &str) -> BatchRequest {
    let ops = json!([{"op":"update_node","id":"page","props":{"name":name}}]);
    batch(p, revision, &format!("rename-{revision}"), ops)
}

fn page(p: &ProjectHandle) -> BatchRequest {
    let ops = json!([{"op":"create_node","id":"page","kind":"page","parentId":null,"props":{"name":"P"}}]);
    batch(p, 0, "page", ops)
}

fn unavailable(p: &ProjectHandle, revision: u64) -> (u64, u64) {
    match p.revision_snapshot(revision).unwrap() {
        RevisionSnapshot::Unavailable { current, oldest } => (current, oldest),
        RevisionSnapshot::Ready(s) => panic!("revision {revision} is ready at {}", s.revision),
    }
}

/// (commit rows, rows with before-images) as stored.
fn stored(root: &Path) -> (i64, i64) {
    let c = Connection::open(root.join("fixture/db.sql")).unwrap();
    c.query_row("SELECT count(*),count(before_json) FROM commits", [], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })
    .unwrap()
}

#[test]
fn every_write_type_rewinds_to_every_earlier_revision() {
    let temp = tempfile::tempdir().unwrap();
    let (_storage, p) = open(temp.path());
    let saved = run(&p);
    check_all(&p, &saved);
    let latest = saved.len() as u64 - 1;
    assert_eq!(unavailable(&p, latest + 1), (latest, 0));
    // A cold reopen (empty node memory) rebuilds the same revisions.
    drop((_storage, p));
    let storage = Storage::from(Store::open(temp.path()).unwrap());
    check_all(&storage.open_project("fixture").unwrap(), &saved);
}

#[test]
fn dry_runs_and_replays_store_no_before_images() {
    let temp = tempfile::tempdir().unwrap();
    let (_storage, p) = open(temp.path());
    let first = page(&p);
    p.apply_batch(first.clone()).unwrap();
    assert_eq!(stored(temp.path()), (1, 1));
    p.dry_run_batch(rename(&p, 1, "Preview")).unwrap();
    assert!(p.apply_batch(first).unwrap().replayed);
    let rejected = json!([{"op":"update_node","id":"missing","props":{"name":"x"}}]);
    assert!(p.apply_batch(batch(&p, 1, "bad", rejected)).is_err());
    assert_eq!(stored(temp.path()), (1, 1));
}

#[test]
fn a_schema_5_project_keeps_its_commits_without_before_images() {
    let temp = tempfile::tempdir().unwrap();
    let (storage, p) = open(temp.path());
    p.apply_batch(page(&p)).unwrap();
    p.apply_batch(rename(&p, 1, "Two")).unwrap();
    drop((storage, p));
    let db = temp.path().join("fixture/db.sql");
    Connection::open(&db)
        .unwrap()
        .execute_batch(
            "ALTER TABLE commits DROP COLUMN before_json;
             UPDATE project_meta SET schema_version=5; PRAGMA user_version=5;",
        )
        .unwrap();
    let storage = Storage::from(Store::open(temp.path()).unwrap());
    let p = storage.open_project("fixture").unwrap();
    let version = |c: &Connection| c.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0));
    assert_eq!(version(&Connection::open(&db).unwrap()).unwrap(), 6);
    assert_eq!(stored(temp.path()), (2, 0));
    assert_eq!(unavailable(&p, 1), (2, 2));
    let two = p.snapshot().unwrap();
    p.apply_batch(rename(&p, 2, "Three")).unwrap();
    assert_eq!(
        p.revision_snapshot(2).unwrap(),
        RevisionSnapshot::Ready(two)
    );
    assert_eq!(unavailable(&p, 1), (3, 2));
}

#[test]
fn a_restored_bundle_reads_from_its_restored_revision() {
    let source = tempfile::tempdir().unwrap();
    let store = Store::open(source.path()).unwrap();
    let project = store.create_project("fixture", "Fixture").unwrap();
    let storage = Storage::from(store.clone());
    let p = storage.open_project("fixture").unwrap();
    p.apply_batch(page(&p)).unwrap();
    p.apply_batch(rename(&p, 1, "Two")).unwrap();
    assert!(matches!(
        p.revision_snapshot(1).unwrap(),
        RevisionSnapshot::Ready(_)
    ));
    let bundle = project.export_bundle().unwrap();
    let target = tempfile::tempdir().unwrap();
    let restored = Store::open(target.path()).unwrap();
    restored.restore_bundle("fixture", &bundle.bytes).unwrap();
    assert_eq!(stored(target.path()), (2, 0));
    let storage = Storage::from(restored);
    let p = storage.open_project("fixture").unwrap();
    assert_eq!(unavailable(&p, 1), (2, 2));
    p.apply_batch(rename(&p, 2, "Three")).unwrap();
    assert!(matches!(
        p.revision_snapshot(2).unwrap(),
        RevisionSnapshot::Ready(_)
    ));
    assert_eq!(unavailable(&p, 1), (3, 2));
}

#[test]
fn a_rewind_applies_at_most_the_commit_bound() {
    let temp = tempfile::tempdir().unwrap();
    let (_storage, p) = open(temp.path());
    p.apply_batch(page(&p)).unwrap();
    let first = p.snapshot().unwrap();
    let latest = MAX_REWIND_COMMITS as u64 + 1;
    for revision in 1..latest {
        p.apply_batch(rename(&p, revision, &format!("Name {revision}")))
            .unwrap();
    }
    assert_eq!(p.snapshot().unwrap().revision, latest);
    assert_eq!(
        p.revision_snapshot(1).unwrap(),
        RevisionSnapshot::Ready(first)
    );
    assert_eq!(unavailable(&p, 0), (latest, 1));
}

#[test]
fn bundles_carry_no_before_images_and_a_restore_drops_crafted_ones() {
    let source = tempfile::tempdir().unwrap();
    let store = Store::open(source.path()).unwrap();
    let project = store.create_project("fixture", "Fixture").unwrap();
    let storage = Storage::from(store);
    let p = storage.open_project("fixture").unwrap();
    p.apply_batch(page(&p)).unwrap();
    p.apply_batch(rename(&p, 1, "Two")).unwrap();
    assert_eq!(stored(source.path()), (2, 2));
    let mut files = bundle_support::unpack(&project.export_bundle().unwrap().bytes);
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("db.sql"), &files["db.sql"]).unwrap();
    let exported = Connection::open(temp.path().join("db.sql")).unwrap();
    let count = "SELECT count(*),count(before_json) FROM commits";
    let rows = exported.query_row(count, [], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
    });
    assert_eq!(rows.unwrap(), (2, 0));
    bundle_support::edit_database(&mut files, "UPDATE commits SET before_json='{}'");
    let target = tempfile::tempdir().unwrap();
    let restored = Store::open(target.path()).unwrap();
    let bytes = bundle_support::pack(files);
    restored.restore_bundle("fixture", &bytes).unwrap();
    assert_eq!(stored(target.path()), (2, 0));
    let p = Storage::from(restored).open_project("fixture").unwrap();
    assert_eq!(unavailable(&p, 1), (2, 2));
}

#[test]
fn a_corrupt_before_image_ends_the_window_at_its_commit() {
    let temp = tempfile::tempdir().unwrap();
    let (_storage, p) = open(temp.path());
    p.apply_batch(page(&p)).unwrap();
    p.apply_batch(rename(&p, 1, "Two")).unwrap();
    p.apply_batch(rename(&p, 2, "Three")).unwrap();
    let c = Connection::open(temp.path().join("fixture/db.sql")).unwrap();
    c.execute(
        "UPDATE commits SET before_json='{\"nodes\":7}' WHERE revision=2",
        [],
    )
    .unwrap();
    assert_eq!(unavailable(&p, 0), (3, 2));
    assert_eq!(unavailable(&p, 1), (3, 2));
    assert!(matches!(
        p.revision_snapshot(2).unwrap(),
        RevisionSnapshot::Ready(s) if s.revision == 2
    ));
}
