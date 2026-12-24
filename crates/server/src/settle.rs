//! A job made or reused by one call and waited for in the same call, so an agent needs no
//! second call that only waits.
use crate::{error::Result, jobs::MAX_WAIT_MS, state::AppState};
use serde_json::Value;
use std::{future::Future, time::Duration};
use tokio::time::Instant;

/// The job `enqueue` returns, once it left `pending` or as it is after `wait_ms`; 0 does not
/// wait. The caller never named a job, so a record evicted between its completion and this
/// read is enqueued again while there is time instead of failing with `JOB_NOT_FOUND`.
pub(crate) async fn settle<F: Future<Output = Result<Value>>>(
    state: &AppState,
    wait_ms: u64,
    enqueue: impl Fn() -> F,
) -> Result<Value> {
    let deadline = Instant::now() + Duration::from_millis(wait_ms.min(MAX_WAIT_MS));
    loop {
        let job = enqueue().await?;
        let left = deadline.saturating_duration_since(Instant::now());
        if job["status"] != "pending" || left.is_zero() {
            return Ok(job);
        }
        let id = job["jobId"].as_str().unwrap_or_default();
        match state.jobs.wait(id, left, state.shutting_down()).await {
            Err(e) if e.0.code == "JOB_NOT_FOUND" && Instant::now() < deadline => continue,
            job => return job,
        }
    }
}
