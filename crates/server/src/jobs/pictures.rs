//! What of a computed scene the HTML preview cannot make itself: the outlines of strokes that taper.
//! Made when it is asked for, from the scene of a job; designs without any never ask.
use super::native;
use crate::{
    error::{ApiError, Result},
    state::AppState,
};
use fagent_paint_core::PaintScene;
use serde_json::{json, Value};
use std::time::Instant;

/// `{outlines:[{nodeId, parts:[d]}]}` of render job `id`; `d` is the outline of a stroke that tapers, by
/// the parts of its vector.
pub(crate) async fn of_job(state: &AppState, id: &str) -> Result<Value> {
    let job = state.jobs.get(id).await?;
    let scene = job.get("scene").filter(|scene| scene.is_object());
    let scene = scene.cloned().ok_or_else(|| {
        ApiError::new(
            "IMAGE_NOT_READY",
            "The scene is pending or failed; inspect job error",
        )
    })?;
    let deadline = Instant::now() + state.config.job_timeout;
    native::blocking(deadline, move |_| {
        let scene: PaintScene = serde_json::from_value(scene)?;
        let mut budget = fagent_vector::Budget::default();
        let outlines = scene.nodes.iter().filter_map(|n| {
            let parts = crate::svg::tapers(n.vector.as_deref()?, &mut budget)?;
            Some(json!({"nodeId":n.id,"parts":parts}))
        });
        Ok(json!({"outlines":outlines.collect::<Vec<_>>()}))
    })
    .await
}
