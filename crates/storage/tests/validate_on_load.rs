//! The full validation of a loaded project: off by default, turned on while the storage runs,
//! and only a report. Temporary roots only.
use fagent_storage::*;
use serde_json::{json, Value};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(20);

fn commit(storage: &Storage, project: &str, key: &str, ops: Value) -> Result<BatchResult> {
    let handle = storage.open_project(project)?;
    let revision = storage.project_meta(project)?.revision;
    handle.apply_batch(BatchRequest {
        project_id: project.into(),
        expected_revision: Some(revision),
        strict: false,
        idempotency_key: key.into(),
        operations: serde_json::from_value(ops).unwrap(),
    })
}

/// A SQLite project whose node `broken` got properties no batch could write.
fn damaged() -> (tempfile::TempDir, Storage, String) {
    let props = r#"{"width":"a secret name","height":10}"#;
    damaged_by(&format!("props_json='{props}'"))
}

/// The same with a parent that takes no children: node memory does not load that.
fn refused() -> (tempfile::TempDir, Storage, String) {
    damaged_by("parent_id='sound'")
}

fn damaged_by(change: &str) -> (tempfile::TempDir, Storage, String) {
    let temp = tempfile::tempdir().unwrap();
    let storage: Storage = Store::open(temp.path()).unwrap().into();
    let project = storage.create_project("damaged", "Damaged").unwrap();
    let id = project.id().to_owned();
    // It keeps the storage open.
    drop(project);
    let node = |id: &str, kind: &str, parent: Option<&str>| {
        json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,
            "props":{"width":10,"height":10}})
    };
    let page = json!({"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}});
    let ops = json!([
        page,
        node("frame", "frame", Some("page")),
        node("broken", "rectangle", Some("frame")),
        node("sound", "rectangle", Some("frame")),
    ]);
    commit(&storage, &id, "seed", ops).unwrap();
    drop(storage);
    let db = rusqlite::Connection::open(temp.path().join("damaged/db.sql")).unwrap();
    let set = format!("UPDATE nodes SET {change} WHERE id='broken'");
    assert_eq!(db.execute(&set, []).unwrap(), 1);
    drop(db);
    let storage = Store::open(temp.path()).unwrap().into();
    (temp, storage, id)
}

fn eventually(what: &str, is: impl Fn() -> bool) {
    let start = Instant::now();
    while !is() {
        assert!(start.elapsed() < PATIENCE, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn listen(storage: &Storage) -> mpsc::Receiver<Finding> {
    let (tell, told) = mpsc::channel();
    storage.on_finding(move |finding| drop(tell.send(finding.clone())));
    told
}

/// What the validation found, as the test expects it.
fn is_the_damage(finding: &Finding, project: &str, revision: u64) {
    assert_eq!(finding.project_id, project);
    assert_eq!(finding.revision, revision);
    assert_eq!(finding.error.code, "VALIDATION_FAILED");
    let node = finding.error.node.as_ref();
    assert_eq!(node.and_then(|n| n.node_id.as_deref()), Some("broken"));
}

#[test]
fn a_load_validates_nothing_until_the_switch_is_on() {
    let (_temp, storage, id) = damaged();
    let told = listen(&storage);
    let (view, _) = storage.latest_view(&id).unwrap();
    assert_eq!(view.node("broken").unwrap().props["height"], 10);
    assert_eq!(storage.memory_stats().memory.admissions, 0);

    // On: the project in memory is looked at now, without another load.
    storage.set_validate_on_load(true);
    is_the_damage(&told.recv_timeout(PATIENCE).unwrap(), &id, 1);
    is_the_damage(&storage.finding(&id).unwrap(), &id, 1);
    let stats = storage.memory_stats().memory;
    assert_eq!((stats.loads, stats.admissions), (1, 1));
    assert_eq!(stats.admission_failures, 1);
    // Turning it on once more is no reason to do it again.
    storage.set_validate_on_load(true);

    // A new load is validated by itself.
    assert!(storage.unload_project(&id));
    assert!(storage.finding(&id).is_none());
    storage.latest_view(&id).unwrap();
    is_the_damage(&told.recv_timeout(PATIENCE).unwrap(), &id, 1);
    assert_eq!(storage.memory_stats().memory.admissions, 2);

    storage.set_validate_on_load(false);
    assert!(storage.unload_project(&id));
    storage.latest_view(&id).unwrap();
    assert!(told.recv_timeout(Duration::from_millis(200)).is_err());
    assert_eq!(storage.memory_stats().memory.admissions, 2);
}

#[test]
fn what_it_found_changes_no_batch_and_ends_with_the_revision() {
    let (_temp, storage, id) = damaged();
    storage.set_validate_on_load(true);
    storage.latest_view(&id).unwrap();
    eventually("nothing was found", || storage.finding(&id).is_some());
    let sound = json!([{"op":"update_node","id":"sound","props":{"name":"S"}}]);
    let broken = json!([{"op":"update_node","id":"broken","props":{"name":"B"}}]);
    let refused = commit(&storage, &id, "touched", broken).unwrap_err();
    assert_eq!(refused.code, "VALIDATION_FAILED");
    assert!(storage.finding(&id).is_some());
    commit(&storage, &id, "beside", sound).unwrap();
    assert!(storage.finding(&id).is_none(), "it was about revision 1");
}

/// The worst damage leaves nothing to validate.
#[test]
fn a_project_that_memory_refuses_is_a_finding_too_and_is_told_once() {
    let (_temp, storage, id) = refused();
    let told = listen(&storage);
    let quiet = |why: &str| {
        let more = told.recv_timeout(Duration::from_millis(200));
        assert!(more.is_err(), "{why}");
    };
    let (view, _) = storage.latest_view(&id).unwrap();
    assert!(view.node("broken").is_some(), "it can be looked at");
    assert_eq!(storage.memory_stats().memory.load_failures, 1);
    quiet("nobody wants to know");
    assert!(storage.finding(&id).is_none());

    // It was refused before the switch was on.
    storage.set_validate_on_load(true);
    is_the_damage(&told.recv_timeout(PATIENCE).unwrap(), &id, 1);
    is_the_damage(&storage.finding(&id).unwrap(), &id, 1);
    // The first batch tries once more, to say why it fails. After it nobody does.
    let sound = json!([{"op":"update_node","id":"sound","props":{"name":"S"}}]);
    commit(&storage, &id, "beside", sound.clone()).unwrap_err();
    is_the_damage(&told.recv_timeout(PATIENCE).unwrap(), &id, 1);
    commit(&storage, &id, "again", sound.clone()).unwrap_err();
    storage.latest_view(&id).unwrap();
    assert_eq!(storage.memory_stats().memory.load_failures, 2);
    quiet("there was no other try");
    is_the_damage(&storage.finding(&id).unwrap(), &id, 1);

    // The next try is told by itself, whoever makes it.
    storage.unload_project(&id);
    assert!(storage.finding(&id).is_none());
    storage.latest_view(&id).unwrap();
    is_the_damage(&told.recv_timeout(PATIENCE).unwrap(), &id, 1);
    storage.unload_project(&id);
    commit(&storage, &id, "first", sound).unwrap_err();
    is_the_damage(&told.recv_timeout(PATIENCE).unwrap(), &id, 1);
    storage.latest_view(&id).unwrap();
    quiet("the batch was the try");
    storage.set_validate_on_load(false);
    assert!(storage.finding(&id).is_none());
}

#[test]
fn a_load_by_a_batch_is_validated_too_and_a_sound_project_gives_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let storage: Storage = Store::open(temp.path()).unwrap().into();
    storage.set_validate_on_load(true);
    let told = listen(&storage);
    let id = storage.create_project("sound", "Sound").unwrap();
    let page = json!([{"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}}]);
    commit(&storage, id.id(), "seed", page).unwrap();
    // The validation of revision 0 may have been given up for the batch; this one is not.
    storage.unload_project(id.id());
    storage.latest_view(id.id()).unwrap();
    let stats = || storage.memory_stats().memory;
    eventually("never validated", || stats().admissions > 0);
    assert_eq!(stats().admission_failures, 0);
    assert!(told.try_recv().is_err());
}

#[test]
fn a_storage_that_closes_is_not_kept_by_its_validations() {
    let (temp, storage, id) = damaged();
    let listener = Arc::new(());
    let kept = listener.clone();
    storage.on_finding(move |_| drop(kept.clone()));
    storage.set_validate_on_load(true);
    storage.latest_view(&id).unwrap();
    drop(storage);
    Store::open(temp.path()).expect("the lock is free at once");
    eventually("the listener is still held", || {
        Arc::strong_count(&listener) == 1
    });
}
