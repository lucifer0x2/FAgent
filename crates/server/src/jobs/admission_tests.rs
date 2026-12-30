use super::*;
use crate::{
    jobs::{retain::RECORD_CAP, SceneRequest},
    state::Config,
};
use fagent_storage::Snapshot;
use std::{path::PathBuf, sync::Arc};
use tokio::sync::{mpsc, watch, Mutex};

fn fixture() -> (Jobs, Snapshot) {
    let (doorbell, _) = mpsc::channel(1);
    let jobs = Jobs {
        table: Mutex::new(Table::default()),
        doorbell,
        config: Arc::new(Config::new(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."),
            0,
        )),
        done: watch::channel(0).0,
        stopping: Default::default(),
        runner_exit: watch::channel(true).1,
    };
    let mut nodes = vec![json!({"id":"page","parentId":null,"kind":"page","sortKey":0,"props":{}})];
    for index in 0..4 {
        nodes.push(json!({"id":format!("f{index}"),"parentId":"page","kind":"frame","sortKey":index,"props":{"width":100,"height":100}}));
    }
    let snapshot = serde_json::from_value(
        json!({"schemaVersion":1,"projectId":"p","slug":"p","name":"P","revision":1,
        "nodes":nodes,"tokens":[],"styles":[],"assets":[],"fonts":[],
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"retain"}}),
    )
    .unwrap();
    (jobs, snapshot)
}

async fn batch(
    jobs: &Jobs,
    snapshot: &Snapshot,
    requests: Vec<SceneRequest>,
) -> Result<Vec<Value>> {
    let shared = SharedSnapshot::past(snapshot.clone());
    jobs.enqueue_shared_batch(&shared, requests).await
}

fn requests(width: f64) -> Vec<SceneRequest> {
    (0..4)
        .map(|index| SceneRequest {
            frame_id: format!("f{index}"),
            revision: 1,
            width,
            height: 100.0,
            theme: "default".into(),
            state: "default".into(),
            scale: 1.0,
        })
        .collect()
}

#[tokio::test]
async fn a_bad_later_frame_admits_nothing() {
    let (jobs, snapshot) = fixture();
    let mut requests = requests(200.0);
    requests[3].width = 100001.0;
    assert_eq!(
        batch(&jobs, &snapshot, requests).await.unwrap_err().value()["error"]["code"],
        "INVALID_REQUEST"
    );
    let table = jobs.table.lock().await;
    assert!(table.entries.is_empty());
    assert_eq!(table.queue.direct_len(), 0);
}

#[tokio::test]
async fn insufficient_batch_capacity_admits_no_partial_jobs_and_retry_reuses_ids() {
    let (jobs, snapshot) = fixture();
    let first = batch(&jobs, &snapshot, requests(200.0)).await.unwrap();
    let mut partial = requests(201.0);
    partial.truncate(2);
    batch(&jobs, &snapshot, partial).await.unwrap();
    let error = batch(&jobs, &snapshot, requests(300.0))
        .await
        .unwrap_err()
        .value();
    assert_eq!(error["error"]["code"], "QUEUE_FULL");
    assert_eq!(error["error"]["retryable"], true);
    assert!(error["error"]["retryAfterMs"].as_u64().unwrap() > 0);
    {
        let table = jobs.table.lock().await;
        assert_eq!(table.entries.len(), 6);
        assert_eq!(table.queue.direct_len(), 6);
    }
    let retry = batch(&jobs, &snapshot, requests(200.0)).await.unwrap();
    assert_eq!(retry, first);
    assert_eq!(jobs.table.lock().await.entries.len(), 6);
}

/// A scene that is there answers whoever reads its bounds, whatever was asked for since: a
/// render of it at another scale, still queued, or one that could not be painted.
#[tokio::test]
async fn a_scene_that_is_there_comes_before_one_that_is_queued() {
    let (jobs, snapshot) = fixture();
    let shared = || SharedSnapshot::past(snapshot.clone());
    let scaled = |scale| SceneRequest {
        scale,
        ..requests(200.0).remove(0)
    };
    let ready = |job: Value, error: Option<Value>| {
        let jobs = &jobs;
        async move {
            let mut table = jobs.table.lock().await;
            let entry = table.entries.iter_mut();
            let entry = entry.rev().find(|e| e.value["jobId"] == job["jobId"]);
            let entry = entry.unwrap();
            entry.value["status"] = json!("ready");
            if let Some(error) = error {
                entry.value["error"] = error;
            }
        }
    };
    let read = || async {
        let job = jobs.scene_shared(shared(), scaled(1.0)).await.unwrap();
        job["jobId"].clone()
    };
    let unpainted = jobs.enqueue_shared(shared(), scaled(3.0)).await.unwrap();
    // Nothing better is there.
    assert_eq!(read().await, unpainted["jobId"]);
    ready(unpainted.clone(), Some(json!({"code":"PIXELS"}))).await;
    jobs.enqueue_shared(shared(), scaled(4.0)).await.unwrap();
    assert_eq!(read().await, unpainted["jobId"]);
    let painted = jobs.enqueue_shared(shared(), scaled(1.0)).await.unwrap();
    assert_ne!(painted["jobId"], unpainted["jobId"]);
    ready(painted.clone(), None).await;
    let late = jobs.enqueue_shared(shared(), scaled(2.0)).await.unwrap();
    assert_eq!(read().await, painted["jobId"]);
    ready(late, Some(json!({"code":"PIXELS"}))).await;
    assert_eq!(read().await, painted["jobId"]);
}

/// A prerender that someone asks for joins the requested renders, so it needs a place among them:
/// else a caller could fill the table by asking for prerenders alone.
#[tokio::test]
async fn an_asked_for_prerender_needs_a_place_among_the_requested_renders() {
    let (jobs, snapshot) = fixture();
    for width in [200.0, 201.0] {
        let batch = batch(&jobs, &snapshot, requests(width)).await;
        assert_eq!(batch.unwrap().len(), 4);
    }
    let asked = requests(300.0).remove(0);
    let shared = || SharedSnapshot::past(snapshot.clone());
    let queued = jobs.prerender_shared(&shared(), asked.clone()).await;
    let queued = queued.unwrap();
    let id = queued["jobId"].as_str().unwrap();
    for refused in [
        jobs.enqueue_shared(shared(), asked.clone()).await.map(drop),
        batch(&jobs, &snapshot, vec![asked.clone()]).await.map(drop),
    ] {
        assert_eq!(refused.unwrap_err().0.code, "QUEUE_FULL");
        let table = jobs.table.lock().await;
        assert!(table.queue.is_background(id));
        assert!(!table.entries.back().unwrap().requested);
    }
    jobs.table.lock().await.queue.pop().unwrap();
    let taken = jobs.enqueue_shared(shared(), asked).await.unwrap();
    assert_eq!(taken["jobId"], id);
    let table = jobs.table.lock().await;
    assert!(!table.queue.is_background(id));
    assert!(table.entries.back().unwrap().requested);
}

/// The HTML preview asks for a frame at rest and in each state, and then for more by the IDs of those jobs.
#[tokio::test]
async fn a_record_that_is_asked_for_again_goes_after_all_others() {
    let (jobs, snapshot) = fixture();
    let ask = |width: f64| {
        let shared = SharedSnapshot::past(snapshot.clone());
        let request = requests(width).remove(0);
        let jobs = &jobs;
        async move {
            let job = jobs.enqueue_shared(shared, request).await.unwrap();
            // It is drawn at once.
            let mut table = jobs.table.lock().await;
            table.queue.pop();
            for entry in &mut table.entries {
                entry.value["status"] = json!("ready");
            }
            job["jobId"].as_str().unwrap().to_owned()
        }
    };
    let mut ids = Vec::new();
    for k in 0..RECORD_CAP {
        ids.push(ask(200.0 + k as f64).await);
    }
    assert_eq!(ask(200.0).await, ids[0], "it is there already");
    for state in [900.0, 901.0] {
        ask(state).await;
    }
    assert!(jobs.get(&ids[0]).await.is_ok());
    let gone = jobs.get(&ids[1]).await.unwrap_err();
    assert_eq!(gone.0.code, "JOB_NOT_FOUND");
    // A prerender of what is there is nobody's request.
    let request = requests(203.0).remove(0);
    let shared = SharedSnapshot::past(snapshot.clone());
    let job = jobs.prerender_shared(&shared, request).await.unwrap();
    assert_eq!(job["jobId"], *ids[3]);
    let table = jobs.table.lock().await;
    assert_eq!(table.entries[0].value["jobId"], *ids[3]);
}

/// The viewer accepts a job only for its requested revision. Job keys hash the layout input,
/// which carries the revision, so an unchanged frame at a new revision gets a fresh job of that
/// revision instead of a reused job labelled with the old one.
#[tokio::test]
async fn unchanged_frames_get_jobs_of_the_new_revision() {
    let (jobs, snapshot) = fixture();
    let first = batch(&jobs, &snapshot, requests(200.0)).await.unwrap();
    let mut next = snapshot.clone();
    next.revision = 2;
    let mut later = requests(200.0);
    for request in &mut later {
        request.revision = 2;
    }
    let second = batch(&jobs, &next, later).await.unwrap();
    for (old, new) in first.iter().zip(&second) {
        assert_eq!(old["revision"], 1);
        assert_eq!(new["revision"], 2);
        assert_ne!(old["jobId"], new["jobId"]);
        assert_ne!(old["sceneKey"], new["sceneKey"]);
    }
}
