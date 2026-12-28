//! The sweep of a host's timer, with a manual clock, and unloading at every step of a batch.
use super::{Memory, MemorySweep};
use crate::{BatchRequest, ReadView, Snapshot, SnapshotCacheIdentity, Storage, Store};
use fagent_node_memory::{Begin, HotProject, ManualClock, Operation, Prepared};
use serde_json::{json, Value};
use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;

const MINUTE: Duration = Duration::from_secs(60);

fn page(name: &str) -> Vec<Operation> {
    let page = json!([{"op":"create_node","id":"page","kind":"page","parentId":null,
        "props":{"name":name}}]);
    serde_json::from_value(page).unwrap()
}

/// Sweeps once a minute, as the timer of a host does.
fn pass(clock: &ManualClock, sweep: &MemorySweep, minutes: usize) {
    for _ in 0..minutes {
        clock.advance(MINUTE);
        assert!(sweep.run());
    }
}

/// `storage` runs its node memory on `clock`. Nothing here reads or writes a project except
/// where it says so.
pub(crate) fn a_project_leaves_an_hour_after_its_last_view(storage: Storage, clock: &ManualClock) {
    let sweep = storage.memory_sweep();
    let slug = format!("idle-{}", uuid::Uuid::new_v4().simple());
    let project = storage.create_project(&slug, "Idle").unwrap();
    let request = BatchRequest {
        project_id: project.id().into(),
        expected_revision: Some(0),
        strict: false,
        idempotency_key: "seed".into(),
        operations: page("Home"),
    };
    project.apply_batch(request).unwrap();
    let resident = || {
        let memory = storage.resident_memory();
        let sum: u64 = memory.projects.iter().map(|project| project.bytes).sum();
        assert_eq!(memory.total_bytes, sum);
        let ids = memory.projects.into_iter().map(|p| (p.project_id, p.bytes));
        ids.collect::<Vec<_>>()
    };
    let tab = storage.latest_view(project.id()).unwrap().0;
    let rows = resident();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, project.id());
    assert!(rows[0].1 > 1_000, "{rows:?}");
    pass(clock, &sweep, 300);
    assert_eq!(resident(), rows, "a tab shows it");
    drop(tab);
    pass(clock, &sweep, 59);
    assert_eq!(
        resident(),
        rows,
        "asking every minute is no access, but it is early"
    );
    pass(clock, &sweep, 1);
    assert_eq!(resident(), []);
    assert_eq!(storage.memory_stats().memory.expired, 1);

    // The timer outlives the storage only until its next sweep, and never holds it open.
    drop((project, storage));
    assert!(!sweep.run());
}

#[test]
fn sqlite_projects_leave_an_hour_after_their_last_view() {
    let root = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::default());
    let mut store = Store::open(root.path()).unwrap();
    Arc::get_mut(&mut store.root).unwrap().memory = Memory::new(clock.clone());
    a_project_leaves_an_hour_after_its_last_view(store.into(), &clock);
    Store::open(root.path()).expect("the lock is free");
}

fn snapshot(revision: u64, name: &str) -> Snapshot {
    serde_json::from_value(json!({
        "schemaVersion":4,"projectId":"proj","slug":"proj","name":"Proj","revision":revision,
        "nodes":[{"id":"page","kind":"page","parentId":null,"sortKey":0,"props":{"name":name}}],
        "tokens":[],"styles":[],"assets":[],"fonts":[],"notes":[],
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"}
    }))
    .unwrap()
}

fn identity(revision: u64) -> SnapshotCacheIdentity {
    SnapshotCacheIdentity {
        project_id: "proj".into(),
        schema_version: 4,
        revision,
        incarnation: "i".into(),
        asset_readiness: vec![],
    }
}

/// A database at one revision, node memory in front of it and how often it was read.
struct Fixture {
    memory: Memory,
    database: Cell<(u64, &'static str)>,
    loads: Cell<usize>,
}

impl Fixture {
    fn new() -> Self {
        Self {
            memory: Memory::default(),
            database: Cell::new((1, "One")),
            loads: Cell::new(0),
        }
    }

    fn load(&self) -> Snapshot {
        self.loads.set(self.loads.get() + 1);
        let (revision, name) = self.database.get();
        snapshot(revision, name)
    }

    fn view(&self) -> Arc<ReadView> {
        let identity = identity(self.database.get().0);
        let load = || Ok((Arc::new(self.load()), Some(identity.clone())));
        let probe = || Ok(Some(identity.clone()));
        self.memory.view_read(probe, load).unwrap().0
    }

    fn write(&self) -> HotProject {
        let revision = self.database.get().0;
        let identity = identity(revision);
        let project = self
            .memory
            .for_write("proj", Some(&identity), revision, || Ok(self.load()));
        project.unwrap()
    }

    /// The database commits first, then the batch publishes, as in both backends.
    fn commit(&self, project: &HotProject, prepared: Prepared<'_>, name: &'static str) {
        self.database.set((self.database.get().0 + 1, name));
        prepared.commit();
        let identity = identity(self.database.get().0);
        self.memory.committed(project, Some(&identity));
    }
}

fn rename(project: &HotProject, revision: u64, name: &str) -> Vec<Operation> {
    assert_eq!(project.view().metadata().revision, revision);
    let rename = json!([{"op":"update_node","id":"page","props":{"name":name}}]);
    serde_json::from_value(rename).unwrap()
}

fn begin<'a>(project: &'a HotProject, revision: u64, name: &str) -> Prepared<'a> {
    let ops = rename(project, revision, name);
    match project.begin(revision, &ops).unwrap() {
        Begin::Ready(prepared) => prepared,
        Begin::Stale => panic!("stale"),
    }
}

/// `(revision, name of the page)`.
fn seen(view: &ReadView) -> (u64, Value) {
    let page = view.node("page").unwrap();
    (view.metadata().revision, page.props["name"].clone())
}

#[test]
fn unloading_under_a_staged_batch_loses_nothing() {
    let f = Fixture::new();
    let project = f.write();
    let prepared = begin(&project, 1, "Two");
    assert!(f.memory.evict("proj"), "a staged batch does not hold it up");
    assert!(!f.memory.evict("proj"), "already gone");
    f.commit(&project, prepared, "Two");
    assert!(f.memory.resident_memory().projects.is_empty());
    assert_eq!(seen(&f.view()), (2, json!("Two")));
    assert_eq!(f.loads.get(), 2);
    // The next batch stages in what that read loaded.
    let project = f.write();
    f.commit(&project, begin(&project, 2, "Three"), "Three");
    assert_eq!(seen(&f.view()), (3, json!("Three")));
    assert_eq!(f.loads.get(), 2);
}

/// Between the unloading and the commit a reader loads the revision the batch starts from.
#[test]
fn a_copy_loaded_while_the_unloaded_batch_commits_is_not_taken_for_current() {
    let f = Fixture::new();
    let project = f.write();
    let prepared = begin(&project, 1, "Two");
    assert!(f.memory.evict("proj"));
    assert_eq!(seen(&f.view()), (1, json!("One")));
    f.commit(&project, prepared, "Two");
    assert_eq!(seen(&f.view()), (2, json!("Two")));
    let project = f.write();
    f.commit(&project, begin(&project, 2, "Three"), "Three");
    assert_eq!(seen(&f.view()), (3, json!("Three")));
}

#[test]
fn a_held_view_outlives_the_unloading() {
    let f = Fixture::new();
    let held = f.view();
    assert!(f.memory.evict("proj"));
    assert!(f.memory.resident_memory().projects.is_empty());
    assert_eq!(seen(&held), (1, json!("One")));
    let project = f.write();
    f.commit(&project, begin(&project, 1, "Two"), "Two");
    assert_eq!(seen(&held), (1, json!("One")));
    assert_eq!(seen(&f.view()), (2, json!("Two")));
}
