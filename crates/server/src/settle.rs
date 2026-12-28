//! A job made or reused by one call and waited for in the same call, so an agent needs no
//! second call that only waits.
use crate::{
    error::Result,
    jobs::MAX_WAIT_MS,
    reads::{held_at, Held},
    state::AppState,
};
use fagent_storage::SharedSnapshot;
use serde_json::Value;
use std::{future::Future, time::Duration};
use tokio::time::Instant;

/// The job `enqueue` returns, once it left `pending` or as it is after `wait_ms`; 0 does not
/// wait.
pub(crate) async fn settle<F: Future<Output = Result<Value>>>(
    state: &AppState,
    wait_ms: u64,
    enqueue: impl Fn() -> F,
) -> Result<Value> {
    let wait = Duration::from_millis(wait_ms.min(MAX_WAIT_MS));
    let deadline = Instant::now() + wait;
    settle_until(state, deadline, enqueue().await?, enqueue).await
}

/// [`settle`] for a job `ask` makes of `revision`. The project is read for that alone: while the
/// call waits it holds none, which for a past revision would be a copy of the whole project.
pub(crate) async fn settle_at<F: Future<Output = Result<Value>>>(
    state: &AppState,
    (project, revision): (&str, u64),
    wait_ms: u64,
    ask: impl Fn(SharedSnapshot) -> F,
) -> Result<Value> {
    let enqueue = || async {
        let Held { shared, turn } = held_at(state, project, revision).await?;
        let job = ask(shared).await;
        drop(turn);
        job
    };
    settle(state, wait_ms, enqueue).await
}

/// [`settle`] for a `job` that `enqueue` has already made, as when several jobs are waited for
/// under one deadline. The caller never named a job, so a record evicted between its completion
/// and this read is enqueued again, and waited for, instead of failing with `JOB_NOT_FOUND`.
/// The job made after the deadline is returned as it is, so evictions never prolong the call.
pub(crate) async fn settle_until<F: Future<Output = Result<Value>>>(
    state: &AppState,
    deadline: Instant,
    mut job: Value,
    enqueue: impl Fn() -> F,
) -> Result<Value> {
    while job["status"] == "pending" {
        // Without time left this reads the record as it is now: it may have ended meanwhile.
        let left = deadline.saturating_duration_since(Instant::now());
        let id = job["jobId"].as_str().unwrap_or_default();
        job = match state.jobs.wait(id, left, state.shutting_down()).await {
            Err(e) if e.0.code == "JOB_NOT_FOUND" && left.is_zero() => return enqueue().await,
            Err(e) if e.0.code == "JOB_NOT_FOUND" => enqueue().await?,
            job => return job,
        };
    }
    Ok(job)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{reads::REBUILDS, state::Config};
    use fagent_storage::Store;
    use serde_json::json;
    use std::cell::Cell;

    /// Every record is evicted before it is read: after the deadline the job made last is the
    /// answer.
    #[tokio::test(start_paused = true)]
    async fn evictions_do_not_prolong_a_call_past_its_deadline() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open(root.path()).unwrap();
        let state = AppState::new(store, Config::new(root.path().into(), 0));
        let made = Cell::new(0);
        let enqueue = || async {
            made.set(made.get() + 1);
            tokio::time::sleep(Duration::from_millis(20)).await;
            Ok(json!({"jobId":format!("job_{}", made.get()),"status":"pending"}))
        };
        let job = settle(&state, 0, enqueue).await.unwrap();
        assert_eq!(job["jobId"], "job_2");
        let before = made.get();
        let job = settle(&state, 100, enqueue).await.unwrap();
        assert_eq!(job["status"], "pending");
        // One each 20 ms, the last at the deadline.
        assert_eq!(made.get() - before, 6);
    }

    /// A state whose worker never answers, with the frames `a`, `b` and `c` at revision 1 and a
    /// later one.
    async fn hanging() -> (tempfile::TempDir, AppState, String) {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("worker")).unwrap();
        let script = "await new Promise(()=>setInterval(()=>{},1000));";
        std::fs::write(root.path().join("worker/cli.mjs"), script).unwrap();
        let store = Store::open(root.path().join("data")).unwrap();
        let project = store.create_project("past", "Past").unwrap();
        let frame = |id: &str| json!({"op":"create_node","id":id,"kind":"frame","parentId":"page","props":{"width":40,"height":30}});
        let page = json!({"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}});
        for (revision, operations) in [
            (0, json!([page, frame("a"), frame("b"), frame("c")])),
            (1, json!([frame("d")])),
        ] {
            let request = json!({"projectId":project.id(),"expectedRevision":revision,
                "idempotencyKey":format!("k{revision}"),"operations":operations});
            project
                .apply_batch(serde_json::from_value(request).unwrap())
                .unwrap();
        }
        let id = project.id().to_owned();
        let state = AppState::new(store, Config::new(root.path().into(), 0));
        (root, state, id)
    }

    /// The jobs there are once there are `count` or a second has passed.
    async fn jobs(state: &AppState, count: usize) -> usize {
        for _ in 0..50 {
            if state.jobs.records().await.len() >= count {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        state.jobs.records().await.len()
    }

    /// Rebuilding a past revision copies the whole project. Calls take turns at that, and one
    /// that waits for its job has given its turn, and the copy, back.
    #[tokio::test]
    async fn a_past_revision_is_held_in_a_turn_and_not_while_its_job_is_waited_for() {
        let (_root, state, project) = hanging().await;
        let ask = |tool: &'static str, frame: &str, revision: u64| {
            let args = json!({"projectId":project,"revision":revision,"frameId":frame,
                "viewport":{"width":40,"height":30},"waitMs":10_000});
            let state = state.clone();
            tokio::spawn(async move {
                match tool {
                    "render_frame" => crate::mcp::render(&state, args).await,
                    _ => crate::inspect::inspect(&state, args).await,
                }
            })
        };
        let others = REBUILDS.acquire_many(2).await.unwrap();
        let mut calls = vec![ask("inspect_layout", "a", 1), ask("render_frame", "b", 1)];
        assert_eq!(jobs(&state, 1).await, 0);
        // The latest revision is no copy.
        calls.push(ask("inspect_layout", "d", 2));
        assert_eq!(jobs(&state, 1).await, 1);
        drop(others);
        calls.push(ask("inspect_layout", "c", 1));
        assert_eq!(jobs(&state, 4).await, 4);
        assert!(calls.iter().all(|call| !call.is_finished()));
        state.begin_shutdown();
        for call in calls {
            call.await.unwrap().unwrap();
        }
    }
}
