//! Stopping the render runner when a host replaces its `AppState`. A stop admits nothing more,
//! fails every queued job, lets the running one finish (or fail at its own deadline) and waits
//! for the loop to exit, which also stops the Chromium worker.
use super::{Jobs, Table};
use crate::error::{ApiError, Result};
use serde_json::json;
use std::{sync::atomic::Ordering, time::Duration};

/// Error of a job admitted after, or queued at, a stop.
pub(crate) const STOPPED: &str = "RENDER_STOPPED";

fn stopped() -> ApiError {
    ApiError::new(STOPPED, "Render service stopped; retry the request")
}

impl Jobs {
    /// Stops the runner. Returns true when the loop exited within `grace`; otherwise its
    /// running job is still finishing and the loop exits right after it records that job.
    pub async fn stop(&self, grace: Duration) -> bool {
        self.stopping.store(true, Ordering::SeqCst);
        // An admission that held the lock before the flag was set queued its work: fail it.
        let cancelled = self.table.lock().await.cancel_queued();
        if cancelled > 0 {
            self.done.send_modify(|n| *n = n.wrapping_add(1));
        }
        // The loop may be parked on the doorbell; a full channel already holds a ring.
        let _ = self.doorbell.try_send(());
        let mut exit = self.runner_exit.clone();
        // A closed channel also means the loop is gone.
        let exited = tokio::time::timeout(grace, exit.wait_for(|exited| *exited))
            .await
            .is_ok();
        exited
    }

    pub(super) fn is_stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    /// Fails admission once `stop` has begun. Callers hold the table lock, so `stop` sees
    /// every job admitted before the flag.
    pub(super) fn check_running(&self) -> Result<()> {
        if self.is_stopping() {
            return Err(stopped());
        }
        Ok(())
    }
}

impl Table {
    /// Marks every queued job failed and empties the queue; returns how many were queued.
    fn cancel_queued(&mut self) -> usize {
        let error = stopped().value()["error"].clone();
        let mut cancelled = 0;
        while let Some(work) = self.queue.pop() {
            if let Some(entry) = self
                .entries
                .iter_mut()
                .find(|e| e.value["jobId"] == work.id)
            {
                entry.value["status"] = json!("failed");
                entry.value["error"] = error.clone();
            }
            cancelled += 1;
        }
        cancelled
    }
}

#[cfg(test)]
#[path = "stop_tests.rs"]
mod tests;
