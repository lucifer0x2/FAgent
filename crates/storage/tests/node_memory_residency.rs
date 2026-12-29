//! Which projects are in RAM, as a host shows it, and unloading them while an agent commits
//! and a tab holds a view.
mod postgres_support;

use fagent_storage::*;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};

fn commit(project: &ProjectHandle, key: &str, operations: Value) -> Result<BatchResult> {
    project.apply_batch(BatchRequest {
        project_id: project.id().into(),
        expected_revision: None,
        strict: false,
        idempotency_key: key.into(),
        operations: serde_json::from_value(operations).unwrap(),
    })
}

fn seed(storage: &Storage, label: &str, frames: usize) -> std::sync::Arc<ProjectHandle> {
    let project = postgres_support::project(storage, label);
    let mut operations =
        vec![json!({"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}})];
    operations.extend((0..frames).map(|i| {
        json!({"op":"create_node","id":format!("frame{i}"),"kind":"frame","parentId":"page",
            "props":{"width":10,"height":10}})
    }));
    commit(&project, "seed", json!(operations)).unwrap();
    project
}

fn listing_and_unloading(storage: &Storage) {
    let (small, large) = (seed(storage, "small", 1), seed(storage, "large", 100));
    let reads = storage.memory_stats();
    let memory = storage.resident_memory();
    let bytes = |id: &str| {
        let project = memory.projects.iter().find(|p| p.project_id == id);
        project.expect("resident").bytes
    };
    assert_eq!(memory.projects.len(), 2);
    assert!(memory.projects.is_sorted_by_key(|p| &p.project_id));
    assert!(bytes(large.id()) > 10 * bytes(small.id()), "{memory:?}");
    assert_eq!(memory.total_bytes, bytes(small.id()) + bytes(large.id()));
    assert_eq!(memory.total_bytes, reads.resident_bytes);

    // Unloading is by ID. A holder of the view keeps it, and the next read loads again.
    let held = storage.latest_view(large.id()).unwrap().0;
    let slug = storage.project_meta(large.id()).unwrap().slug;
    assert!(!storage.unload_project(&slug));
    assert!(storage.unload_project(large.id()));
    assert!(!storage.unload_project(large.id()));
    let left = storage.resident_memory();
    assert_eq!(left.projects.len(), 1);
    assert_eq!(left.projects[0].project_id, small.id());
    assert_eq!(held.len(), 101);
    let again = storage.latest_view(large.id()).unwrap().0;
    assert!(!std::sync::Arc::ptr_eq(&held, &again));
    assert_eq!(again.metadata(), held.metadata());
    // The same project without the stamps of what was written since its first load.
    let loaded = storage.resident_memory().total_bytes;
    assert!(loaded <= memory.total_bytes && loaded > left.total_bytes);
}

/// An agent commits, a tab reads and the user unloads, all at the same time.
fn unloading_during_commits(storage: &Storage) {
    const COMMITS: u64 = 60;
    let project = seed(storage, "busy", 20);
    let done = AtomicBool::new(false);
    let unloaded = std::thread::scope(|scope| {
        let unloading = scope.spawn(|| {
            let mut unloaded = 0;
            while !done.load(Ordering::Relaxed) {
                unloaded += usize::from(storage.unload_project(project.id()));
                std::thread::yield_now();
            }
            unloaded
        });
        let reading = scope.spawn(|| {
            let mut last = 0;
            while !done.load(Ordering::Relaxed) {
                let view = storage.latest_view(project.id()).unwrap().0;
                let revision = view.metadata().revision;
                assert!(revision >= last, "{revision} after {last}");
                let width = &view.node("frame7").unwrap().props["width"];
                assert_eq!(width, &json!(9 + revision), "at {revision}");
                last = revision;
            }
        });
        for n in 0..COMMITS {
            let operations = json!([{"op":"update_node","id":"frame7","props":{"width":11 + n}}]);
            let result = commit(&project, &format!("edit{n}"), operations).unwrap();
            assert_eq!(result.committed_revision, 2 + n);
        }
        done.store(true, Ordering::Relaxed);
        reading.join().unwrap();
        unloading.join().unwrap()
    });
    assert!(unloaded > 5, "unloaded only {unloaded} times");
    let database = storage.database_snapshot(project.id()).unwrap().0;
    assert_eq!(database.revision, 1 + COMMITS);
    assert_eq!(storage.snapshot(project.id()).unwrap(), *database);
}

#[test]
fn sqlite_lists_and_unloads() {
    let root = tempfile::tempdir().unwrap();
    let storage: Storage = Store::open(root.path()).unwrap().into();
    listing_and_unloading(&storage);
    // The list comes from RAM alone: it still answers when the data root is not readable.
    let memory = storage.resident_memory();
    let moved = root.path().with_extension("moved");
    std::fs::rename(root.path(), &moved).unwrap();
    assert!(storage.list_projects().is_err());
    assert_eq!(storage.resident_memory(), memory);
    std::fs::rename(&moved, root.path()).unwrap();
}

#[test]
fn sqlite_unloading_during_commits_loses_nothing() {
    let root = tempfile::tempdir().unwrap();
    unloading_during_commits(&Store::open(root.path()).unwrap().into());
}

#[test]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
fn postgres_lists_and_unloads() {
    listing_and_unloading(&postgres_support::setup().1);
    unloading_during_commits(&postgres_support::setup().1);
}
