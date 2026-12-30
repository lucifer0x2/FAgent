//! What of a computed scene the HTML preview cannot make itself, as data URIs: the tiles of noise and
//! patterns, meshes, and nodes with effects on whole pixels; and the outlines of strokes that taper. Made
//! when it is asked for, from the scene of a job and the resources that scene names, and kept with the job;
//! designs without any never ask.
use super::{export_resources::AssetSource, native, resource_bytes::ResourceBytes, Jobs, Table};
use crate::{
    error::{ApiError, Result},
    state::AppState,
};
use axum::body::Bytes;
use base64::{engine::general_purpose::STANDARD, Engine};
use fagent_paint_core::{PaintScene, RenderOptions};
use fagent_paint_vello::export::{pictures, Embedded};
use serde_json::{json, Value};
use std::{future::Future, sync::Arc, time::Instant};
use tokio::sync::OnceCell;

/// Bytes of the answers that all jobs keep together. The outlines of the largest frame alone take 28 MB.
const KEPT: usize = 32 << 20;

/// Bytes of the PNG files in one answer, which are a third more there, so that it can be kept. Where they would be more,
/// the pictures have fewer pixels. Outlines leave less for them, but never less than [`LEAST`].
const FILES: usize = KEPT / 10 * 7;
const LEAST: usize = 1 << 20;
// In base64, and with what is around them.
const _: () = assert!(FILES / 3 * 4 + (1 << 20) < KEPT);

/// What is made for a job.
struct Answer {
    bytes: Bytes,
    /// Something could not be read just now, and has a placeholder: it is made again for the next one who asks.
    is_passing: bool,
}

/// Why nothing is kept.
enum Unkept {
    Passing(Bytes),
    Failed(ApiError),
}

/// The answer of a job, once somebody has asked. Who asks while it is made waits for it.
pub(super) type Pictures = Arc<OnceCell<Bytes>>;

/// `{paints:[{paint, uri, area}], nodes:[{nodeId, uri, area}], outlines:[{nodeId, parts:[d]}]}` of render
/// job `id`, as JSON; `area` is x, y, width and height in px, as [`Embedded::area`], and `d` the outline of a
/// stroke that tapers, by the parts of its vector.
pub(crate) async fn of_job(state: &AppState, id: &str) -> Result<Bytes> {
    let deadline = Instant::now() + state.config.job_timeout;
    let store = state.store.clone();
    let make = |scene: Value| async move {
        let project = scene["provenance"]["projectId"].as_str();
        let source = AssetSource {
            store,
            project_id: project.unwrap_or_default().to_owned(),
            cached: None,
            deadline: None,
        };
        native::blocking(deadline, move |control| draw(&source, scene, &control)).await
    };
    state.jobs.pictures(id, make).await
}

fn draw(source: &AssetSource, scene: Value, control: &native::Control) -> Result<Answer> {
    let scene: PaintScene = serde_json::from_value(scene)?;
    let mut bytes = ResourceBytes::default();
    for font in &scene.fonts {
        bytes
            .fonts
            .insert(font.id.clone(), source.read_font(&font.id)?);
        control.check()?;
    }
    let mut is_passing = false;
    for asset in &scene.assets {
        // Without it there is a placeholder, as in the preview around it.
        match (source.store.open_project(&source.project_id)).and_then(|p| p.read_asset(&asset.id))
        {
            Ok(found) => {
                bytes.assets.insert(asset.id.clone(), found);
            }
            Err(error) => is_passing |= !is_gone(&error.code),
        }
        control.check()?;
    }
    let cancelled = || control.check().is_err();
    let options = RenderOptions {
        strict: false,
        // Nothing as large as the frame is drawn.
        max_pixels: u64::MAX,
        cancelled: Some(&cancelled),
        ..RenderOptions::default()
    };
    let mut tapers = crate::svg::Tapers::default();
    let outlines = scene.nodes.iter().filter(|n| !n.hidden).filter_map(|n| {
        let parts = tapers.of(n.vector.as_deref()?)?;
        let parts: Vec<Option<&str>> = parts.iter().map(Option::as_deref).collect();
        Some(json!({"nodeId":n.id,"parts":parts}))
    });
    let outlines = json!(outlines.collect::<Vec<_>>());
    let taken = serde_json::to_vec(&outlines)?.len() / 4 * 3;
    let files = FILES.saturating_sub(taken).max(LEAST);
    let made = pictures(&scene, &bytes.paint(), &options, files);
    control.check()?;
    let made = made.map_err(|error| ApiError::new(&error.code, &error.message))?;
    let with = |key: &str, value: Value, picture: &Embedded| {
        let uri = format!("data:image/png;base64,{}", STANDARD.encode(&picture.png));
        json!({key:value,"uri":uri,"area":picture.area})
    };
    let paints = made.paints.iter();
    let nodes = made.nodes.iter();
    let answer = json!({
        "paints":paints.map(|(paint, p)| with("paint", json!(paint), p)).collect::<Vec<_>>(),
        "nodes":nodes.map(|(id, p)| with("nodeId", json!(id), p)).collect::<Vec<_>>(),
        "outlines":outlines,
    });
    Ok(Answer {
        bytes: serde_json::to_vec(&answer)?.into(),
        is_passing,
    })
}

/// Whether an asset that failed to be read with `code` will not be there later either.
fn is_gone(code: &str) -> bool {
    code.starts_with("ASSET_")
}

impl Jobs {
    /// The answer of job `id`, which `make` makes of its scene the first time.
    async fn pictures<F: Future<Output = Result<Answer>>>(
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
        let make = || async {
            match make(scene).await {
                Ok(answer) if answer.is_passing => Err(Unkept::Passing(answer.bytes)),
                Ok(answer) => Ok(answer.bytes),
                Err(error) => Err(Unkept::Failed(error)),
            }
        };
        let made = match pictures.get_or_try_init(make).await {
            Ok(made) => made.clone(),
            Err(Unkept::Passing(made)) => return Ok(made),
            Err(Unkept::Failed(error)) => return Err(error),
        };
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
