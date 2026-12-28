//! What a host in the same process sees and decides about the projects in RAM, and the timer
//! that drops idle ones (their idle time itself: `storage::memory::residency_tests`).
use fagent_server::{
    embed::{LocalViewer, ProjectChange, ViewRead},
    AppState, Config, RenderBackend,
};
use fagent_storage::{PostgresBackend, ReadView, Storage, Store};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::{path::PathBuf, sync::Arc, time::Duration};

fn state(storage: Storage) -> AppState {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    AppState::new(
        storage,
        Config::for_backend(workspace, 0, RenderBackend::Vello),
    )
}

fn storage(root: &tempfile::TempDir) -> Storage {
    Store::open(root.path().join("data")).unwrap().into()
}

fn commit(storage: &Storage, project: &str, key: &str, operations: Value) -> u64 {
    let request = json!({"projectId":project,"idempotencyKey":key,"operations":operations});
    let project = storage.open_project(project).unwrap();
    let request = serde_json::from_value(request).unwrap();
    project.apply_batch(request).unwrap().committed_revision
}

/// A project with one page, at revision 1; its ID.
fn seed(storage: &Storage, slug: &str) -> String {
    let id = storage.create_project(slug, slug).unwrap().id().to_owned();
    let page = json!([{"op":"create_node","id":"page","kind":"page","parentId":null,
        "props":{"name":"Home"}}]);
    assert_eq!(commit(storage, &id, "seed", page), 1);
    id
}

async fn view(viewer: &LocalViewer, project: &str) -> Arc<ReadView> {
    match viewer.view(project, None).await.unwrap() {
        ViewRead::View { view, .. } => view,
        ViewRead::Unchanged => panic!("no version was named"),
    }
}

/// The user unloads a project that is open in a tab, and an agent goes on writing it.
#[tokio::test]
async fn a_viewer_lists_and_unloads_what_is_in_memory() {
    let root = tempfile::tempdir().unwrap();
    let storage = storage(&root);
    let viewer = LocalViewer::new(state(storage.clone()));
    assert_eq!(viewer.resident_memory(), Default::default());
    let (first, second) = (seed(&storage, "first"), seed(&storage, "second"));
    let ids = || {
        let memory = viewer.resident_memory();
        let sum: u64 = memory.projects.iter().map(|project| project.bytes).sum();
        assert_eq!(memory.total_bytes, sum);
        let ids = memory.projects.into_iter();
        ids.map(|project| project.project_id).collect::<Vec<_>>()
    };
    let mut both = [first.clone(), second.clone()];
    both.sort();
    assert_eq!(ids(), both);

    let tab = view(&viewer, &first).await;
    let mut changes = std::pin::pin!(viewer.follow(&first, 1).await.unwrap());
    assert!(!viewer.unload_project("first"), "a slug is no ID");
    assert!(viewer.unload_project(&first));
    assert!(!viewer.unload_project(&first));
    assert_eq!(ids(), [second]);
    assert_eq!(tab.node("page").unwrap().props["name"], "Home");

    let rename = json!([{"op":"update_node","id":"page","props":{"name":"Start"}}]);
    assert_eq!(commit(&storage, &first, "rename", rename), 2);
    let change = tokio::time::timeout(Duration::from_secs(10), changes.next()).await;
    assert_eq!(change.unwrap(), Some(ProjectChange::Commit { revision: 2 }));
    let next = view(&viewer, &first).await;
    assert_eq!(next.node("page").unwrap().props["name"], "Start");
    assert_eq!(ids(), both, "the batch loaded it again");
}

const MINUTE: Duration = Duration::from_secs(60);

fn sweeps(storage: &Storage) -> u64 {
    storage.memory_stats().memory.sweeps
}

/// Nobody reads or writes, and no listener runs. Time is paused.
async fn once_a_minute_until_the_state_shuts_down(storage: Storage) {
    let first = state(storage.clone());
    tokio::time::sleep(MINUTE - Duration::from_secs(1)).await;
    assert_eq!(sweeps(&storage), 0);
    tokio::time::sleep(60 * MINUTE).await;
    assert_eq!(sweeps(&storage), 60);

    // A host that replaces the state over the same storage ends one timer and starts another.
    first.begin_shutdown();
    let second = state(storage.clone());
    tokio::time::sleep(10 * MINUTE + Duration::from_secs(1)).await;
    assert_eq!(sweeps(&storage), 70);
    second.begin_shutdown();
    tokio::time::sleep(10 * MINUTE).await;
    assert_eq!(sweeps(&storage), 70);
}

#[tokio::test(start_paused = true)]
async fn sqlite_is_swept_about_once_a_minute() {
    let root = tempfile::tempdir().unwrap();
    once_a_minute_until_the_state_shuts_down(storage(&root)).await;
}

#[tokio::test(start_paused = true)]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
async fn postgres_is_swept_about_once_a_minute() {
    let url = std::env::var("TASK19_POSTGRES_URL").expect("run scripts/task19-check.sh");
    let open = || Storage::new(PostgresBackend::connect(&url).unwrap());
    once_a_minute_until_the_state_shuts_down(open()).await;
}

/// A state that is dropped without a shutdown takes its timer along, and the timer keeps
/// neither the state nor the storage: another process can open the data root at once.
#[tokio::test(start_paused = true)]
async fn the_timer_keeps_neither_the_state_nor_the_storage() {
    let root = tempfile::tempdir().unwrap();
    let first = storage(&root);
    let state = state(first.clone());
    tokio::time::sleep(2 * MINUTE + Duration::from_secs(1)).await;
    assert_eq!(sweeps(&first), 2);
    assert!(state.stop_jobs(MINUTE).await);
    drop(state);
    tokio::time::sleep(10 * MINUTE).await;
    assert_eq!(sweeps(&first), 2);
    drop(first);
    Store::open(root.path().join("data")).expect("the lock is free");
}

/// The host lets go of a state and its storage while the timer waits for its next minute.
#[tokio::test(start_paused = true)]
async fn a_waiting_timer_does_not_hold_the_lock_of_the_data_root() {
    let root = tempfile::tempdir().unwrap();
    let state = state(storage(&root));
    tokio::time::sleep(MINUTE + Duration::from_secs(30)).await;
    state.begin_shutdown();
    assert!(state.stop_jobs(MINUTE).await);
    drop(state);
    Store::open(root.path().join("data")).expect("the lock is free");
}
