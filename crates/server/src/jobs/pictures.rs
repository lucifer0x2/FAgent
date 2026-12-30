//! What of a computed scene the HTML preview cannot make itself: the outlines of strokes that taper.
//! Made when it is asked for, from the scene of a job, and kept with that; designs without any never ask.
use super::{native, Jobs, Table};
use crate::{
    error::{ApiError, Result},
    state::AppState,
};
use axum::body::Bytes;
use fagent_paint_core::PaintScene;
use serde_json::{json, Value};
use std::{future::Future, sync::Arc, time::Instant};
use tokio::sync::OnceCell;

/// Bytes of the answers that all jobs keep together. Those for the largest frame take 28 MB.
const KEPT: usize = 32 << 20;

/// The answer of a job, once somebody has asked. Who asks while it is made waits for it.
pub(super) type Pictures = Arc<OnceCell<Bytes>>;

/// `{outlines:[{nodeId, parts:[d]}]}` of render job `id`, as JSON; `d` is the outline of a stroke that
/// tapers, by the parts of its vector.
pub(crate) async fn of_job(state: &AppState, id: &str) -> Result<Bytes> {
    let deadline = Instant::now() + state.config.job_timeout;
    let make = |scene| async move {
        native::blocking(deadline, move |_| {
            let scene: PaintScene = serde_json::from_value(scene)?;
            let mut tapers = crate::svg::Tapers::default();
            let outlines = scene.nodes.iter().filter(|n| !n.hidden).filter_map(|n| {
                let parts = tapers.of(n.vector.as_deref()?)?;
                let parts: Vec<Option<&str>> = parts.iter().map(Option::as_deref).collect();
                Some(json!({"nodeId":n.id,"parts":parts}))
            });
            let answer = json!({"outlines":outlines.collect::<Vec<_>>()});
            Ok(serde_json::to_vec(&answer)?.into())
        })
        .await
    };
    state.jobs.pictures(id, make).await
}

impl Jobs {
    /// The answer of job `id`, which `make` makes of its scene the first time.
    async fn pictures<F: Future<Output = Result<Bytes>>>(
        &self,
        id: &str,
        make: impl FnOnce(Value) -> F,
    ) -> Result<Bytes> {
        let (pictures, scene) = {
            let table = self.table.lock().await;
            let entry = table.entries.iter().find(|e| e.value["jobId"] == id);
            let entry =
                entry.ok_or_else(|| ApiError::new("JOB_NOT_FOUND", "Render job is unavailable"))?;
            if let Some(made) = entry.pictures.get() {
                return Ok(made.clone());
            }
            let scene = entry.value.get("scene").filter(|scene| scene.is_object());
            let scene = scene.ok_or_else(|| {
                ApiError::new(
                    "IMAGE_NOT_READY",
                    "The scene is pending or failed; inspect job error",
                )
            })?;
            (entry.pictures.clone(), scene.clone())
        };
        let made = pictures.get_or_try_init(|| make(scene)).await?.clone();
        self.table.lock().await.keep_pictures(KEPT);
        Ok(made)
    }
}

impl Table {
    /// Lets go of the answers of the oldest jobs, so that all take `most` bytes at most.
    fn keep_pictures(&mut self, most: usize) {
        let mut left = most;
        for entry in self.entries.iter_mut().rev() {
            let own = entry.pictures.get().map_or(0, Bytes::len);
            match left.checked_sub(own) {
                Some(rest) => left = rest,
                None => entry.pictures = Pictures::default(),
            }
        }
    }
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
mod tests;
