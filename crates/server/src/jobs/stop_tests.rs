//! A stop through the real runner: queued jobs fail with `RENDER_STOPPED`, the running one
//! finishes, and nothing is admitted afterwards.
use super::*;
use crate::{jobs::SceneRequest, state::Config, RenderBackend};
use fagent_storage::{SharedSnapshot, Storage, Store};
use serde_json::Value;
use std::{future::pending, sync::Arc, time::Instant};
use tokio::sync::broadcast;

fn fixture(frames: usize) -> (tempfile::TempDir, Storage, SharedSnapshot) {
    let root = tempfile::tempdir().unwrap();
    let store: Storage = Store::open(root.path().join("data")).unwrap().into();
    let project = store.create_project("stop", "Stop").unwrap();
    let mut operations =
        vec![json!({"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}})];
    for index in 0..frames {
        operations.push(
            json!({"op":"create_node","id":format!("f{index}"),"kind":"frame",
            "parentId":"page","props":{"width":10,"height":10,"fill":"#123456"}}),
        );
    }
    let request = serde_json::from_value(json!({"projectId":project.id(),
        "expectedRevision":0,"idempotencyKey":"design","operations":operations}))
    .unwrap();
    project.apply_batch(request).unwrap();
    let snapshot = store.reader_snapshot(project.id()).unwrap().shared;
    (root, store, snapshot)
}

fn request(frame: usize) -> SceneRequest {
    SceneRequest {
        frame_id: format!("f{frame}"),
        revision: 1,
        width: 10.0,
        height: 10.0,
        theme: "default".into(),
        state: "default".into(),
        scale: 1.0,
    }
}

fn start(root: &tempfile::TempDir, store: &Storage) -> Arc<Jobs> {
    let config = Config::for_backend(root.path().into(), 0, RenderBackend::Vello);
    Jobs::start(Arc::new(config), broadcast::channel(8).0, store.clone())
}

async fn status(jobs: &Jobs, id: &str) -> Value {
    jobs.wait(id, Duration::from_secs(5), pending())
        .await
        .unwrap()
}

fn id(job: &Value) -> String {
    job["jobId"].as_str().unwrap().to_owned()
}

#[tokio::test(flavor = "current_thread")]
async fn queued_jobs_fail_cleanly_and_nothing_is_admitted_after_stop() {
    let (root, store, snapshot) = fixture(3);
    let jobs = start(&root, &store);
    // A current-thread runtime runs the loop only when this task yields: all three are queued.
    let queued = jobs.enqueue_shared_batch(&snapshot, (0..3).map(request).collect());
    let ids: Vec<_> = queued.await.unwrap().iter().map(id).collect();
    let started = Instant::now();
    assert!(jobs.stop(Duration::from_secs(5)).await);
    assert!(started.elapsed() < Duration::from_secs(5));
    for id in &ids {
        let job = status(&jobs, id).await;
        assert_eq!(job["status"], "failed", "{job}");
        assert_eq!(job["error"]["code"], STOPPED, "{job}");
        assert_eq!(job["error"]["retryable"], true, "{job}");
    }
    let late = jobs.enqueue_shared(snapshot, request(0)).await.unwrap_err();
    assert_eq!(late.0.code, STOPPED);
    // Stopping again is harmless and returns at once.
    assert!(jobs.stop(Duration::from_millis(100)).await);
}

#[tokio::test(flavor = "current_thread")]
async fn the_running_job_finishes_before_the_runner_exits() {
    let (root, store, snapshot) = fixture(2);
    let jobs = start(&root, &store);
    let queued = jobs.enqueue_shared_batch(&snapshot, (0..2).map(request).collect());
    let queued = queued.await.unwrap();
    let (first, second) = (id(&queued[0]), id(&queued[1]));
    // Yield until the runner has taken the first job; it is now running.
    let deadline = Instant::now() + Duration::from_secs(5);
    while jobs.table.lock().await.queue.direct_len() == 2 {
        assert!(Instant::now() < deadline, "runner never took a job");
        tokio::task::yield_now().await;
    }
    assert!(jobs.stop(Duration::from_secs(10)).await);
    let first = status(&jobs, &first).await;
    assert_eq!(first["status"], "ready", "{first}");
    assert!(first.get("error").is_none(), "{first}");
    // The second job was queued at the stop, unless the runner had already started it too.
    let second = status(&jobs, &second).await;
    match second["status"].as_str() {
        Some("ready") => assert!(second.get("error").is_none(), "{second}"),
        _ => assert_eq!(second["error"]["code"], STOPPED, "{second}"),
    }
    assert!(*jobs.runner_exit.borrow());
}
