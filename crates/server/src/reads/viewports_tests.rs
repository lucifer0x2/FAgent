//! The trusted viewport scope covers exactly the full expansion's frame subtree; one deadline
//! and one revision hold for all that a waiting read does.
use super::scope_ids;
use crate::{error::Result, reads::scoped_tree_fixture::fixture, state::AppState, state::Config};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[test]
fn scoped_viewport_ids_match_full_expansion_for_authored_frames() {
    let (_dir, storage, id) = fixture();
    let shared = storage.shared_database(&id).unwrap();
    let scoped = shared
        .trusted_scoped()
        .unwrap()
        .expect("builtin committed source");
    for frame in [
        "frame",
        "master",
        "definitions",
        "nested-master",
        "incoming",
    ] {
        let full = scope_ids(&shared.snapshot, None, frame).unwrap();
        let actual = scope_ids(&shared.snapshot, Some(&scoped), frame).unwrap();
        assert_eq!(actual, full, "{frame}");
        assert!(full.contains(frame));
    }
    let placed = scope_ids(&shared.snapshot, Some(&scoped), "frame").unwrap();
    assert!(placed.contains("placed/nested/copy"));
}

/// A state whose worker never answers, and the fixture project read once, so that node memory
/// holds it.
async fn hanging() -> (tempfile::TempDir, tempfile::TempDir, AppState, String) {
    let (data, storage, project) = fixture();
    let workspace = tempfile::tempdir().unwrap();
    std::fs::create_dir(workspace.path().join("worker")).unwrap();
    let script = "await new Promise(()=>setInterval(()=>{},1000));";
    std::fs::write(workspace.path().join("worker/cli.mjs"), script).unwrap();
    let state = AppState::new(storage, Config::new(workspace.path().into(), 0));
    context(&state, &project, json!({})).await.unwrap();
    let target = project.clone();
    let source = state.db(move |s| s.scoped_snapshot(&target, "frame"));
    assert!(source.await.unwrap().from_memory);
    (data, workspace, state, project)
}

async fn context(state: &AppState, project: &str, extra: Value) -> Result<Value> {
    let mut args = json!({"projectId":project,"frameId":"frame"});
    let extra = extra.as_object().unwrap().clone();
    args.as_object_mut().unwrap().extend(extra);
    crate::reads::read(state, "get_design_context", args).await
}

/// A page the budget cannot hold fails on the memory view and is read again on the database:
/// at the same revision, under the same deadline.
#[tokio::test(flavor = "multi_thread")]
async fn a_retried_read_keeps_its_deadline_and_revision() {
    let (_data, _workspace, state, project) = hanging().await;
    let started = Instant::now();
    let waiter = {
        let (state, project) = (state.clone(), project.clone());
        let args = json!({"viewports":[{"width":320,"height":200}],"budget":1024,"waitMs":1500});
        tokio::spawn(async move { context(&state, &project, args).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    let revision = state.project_meta(project.clone()).await.unwrap().revision;
    let request = json!({"projectId":project,"expectedRevision":revision,"idempotencyKey":"edit",
        "operations":[{"op":"update_node","id":"outgoing","props":{"height":30}}]});
    let request = serde_json::from_value(request).unwrap();
    let id = project.clone();
    let edit = state.db(move |s| s.open_project(&id)?.apply_batch(request));
    edit.await.unwrap();
    let error = waiter.await.unwrap().unwrap_err();
    assert_eq!(error.0.code, "CONTEXT_ITEM_TOO_LARGE");
    let took = started.elapsed();
    assert!(took >= Duration::from_millis(1500), "{took:?}");
    assert!(took < Duration::from_millis(2900), "{took:?}");
    let jobs = state.jobs.records().await;
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    assert_eq!(jobs[0]["revision"], revision);
}

/// A job that ended and was evicted before the read saw it is made again and waited for.
#[tokio::test(flavor = "multi_thread")]
async fn the_replacement_of_an_evicted_job_is_waited_for_until_the_deadline() {
    let (_data, _workspace, state, project) = hanging().await;
    let started = Instant::now();
    let waiter = {
        let (state, project) = (state.clone(), project.clone());
        let args = json!({"viewports":[{"width":320,"height":200}],"waitMs":1500});
        tokio::spawn(async move { context(&state, &project, args).await })
    };
    let mut evicted = Vec::new();
    for _ in 0..2 {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let id = state.jobs.records().await[0]["jobId"].clone();
        state.jobs.evict(id.as_str().unwrap()).await;
        evicted.push(id);
    }
    let page = waiter.await.unwrap().unwrap();
    let took = started.elapsed();
    assert_eq!(page["computed"]["status"], "pending");
    let job = &page["computed"]["viewports"][0]["jobId"];
    assert!(job.is_string() && !evicted.contains(job), "{job}");
    assert!(took >= Duration::from_millis(1500), "{took:?}");
    assert!(took < Duration::from_millis(2900), "{took:?}");
}
