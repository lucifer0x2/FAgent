//! A job made or reused by one call and waited for in the same call, so an agent needs no
//! second call that only waits.
use crate::{error::Result, jobs::MAX_WAIT_MS, state::AppState};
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
    use crate::state::Config;
    use fagent_storage::Store;
    use serde_json::json;
    use std::cell::Cell;

    /// Every record is evicted before it is read: after the deadline the job made last is the
    /// answer.
    #[tokio::test]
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
        assert!((3..12).contains(&(made.get() - before)), "{}", made.get());
    }
}
