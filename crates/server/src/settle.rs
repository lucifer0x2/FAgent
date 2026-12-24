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
            Err(e) if e.0.code == "JOB_NOT_FOUND" => enqueue().await?,
            job => return job,
        };
    }
    Ok(job)
}
