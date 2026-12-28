//! The one-call mode: a frame at an exact revision, viewport, theme and state. It reuses any
//! job holding that computed scene (a past render, a prerender, any output scale), else makes
//! one, waits for it and returns the first page of rows.
use super::{diagnostics, fields, nodes, page, pagination, rows, Request};
use crate::{
    error::{ApiError, Result},
    jobs::{SceneRequest, MAX_WAIT_MS},
    settle::settle_at,
    state::AppState,
};
use serde_json::{json, Value};

/// Rows, stated in `schemaVersion`; the object form of the job mode is 1.
const VERSION: u32 = 2;
/// Bytes of one page unless the call sets `budget`, the largest one it may set.
const DEFAULT_BUDGET: usize = 65_536;

pub(super) async fn inspect(state: &AppState, req: Request) -> Result<Value> {
    let limit = req.page_limit()?;
    let fields = fields(req.fields.as_deref())?;
    let scene = request(&req)?;
    // The arguments determine the scene, so the cursor binds them, not the job: a later page
    // is right after a commit, and after the job was evicted and made again.
    let identity = json!(["inspect_layout.frame", req.project_id, scene, req.node_ids]);
    let (scope, offset) = pagination::scope_of(&identity, req.cursor.as_deref())?;
    let at = (req.project_id.as_str(), scene.revision);
    let ask = |shared| state.jobs.scene_shared(shared, scene.clone());
    let job = settle_at(state, at, req.wait_ms.unwrap_or(MAX_WAIT_MS), ask).await?;

    let mut response = json!({"schemaVersion":VERSION,"projectId":job["projectId"],"revision":job["revision"],"jobId":job["jobId"],"sceneKey":job["sceneKey"],"status":job["status"]});
    if job["status"] != "ready" {
        // Pending: the same call goes on waiting for this job. Failed: why there is no scene.
        if let Some(error) = job.get("error") {
            response["error"] = error.clone();
        }
        return Ok(response);
    }
    response["provenance"] = provenance(&job);
    // A frame may place its own theme, so the rows compare with the frame, not the request.
    let theme = job["scene"]["nodes"][0]["effectiveTheme"].clone();
    response["effectiveTheme"] = theme.clone();
    // The scene is complete without its PNG: a paint error is reported next to the bounds.
    for (key, name) in [("imageUrl", "imageUrl"), ("error", "imageError")] {
        if let Some(value) = job.get(key) {
            response[name] = value.clone();
        }
    }
    if let Some(pixels) = scaled(&job) {
        response["image"] = pixels;
    }
    let unready: Vec<_> = job["readiness"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|resource| resource["status"] != "ready")
        .collect();
    if !unready.is_empty() {
        response["readiness"] = json!(unready);
    }
    response["nodeColumns"] = json!(rows::columns(&fields));
    if fields.contains(&"lines") {
        response["lineColumns"] = json!(rows::LINE);
    }
    let budget = req.budget.unwrap_or(DEFAULT_BUDGET);
    let wanted = req.wanted();
    let shape = |list: &mut Vec<Value>| rows::diagnostics(list);
    let (diagnostics, diagnostics_page) =
        diagnostics(&job, &req, wanted.as_ref(), Some(budget), shape)?;
    response["diagnostics"] = json!(diagnostics);
    if let Some(meta) = diagnostics_page {
        response["diagnosticsPage"] = meta;
    }
    response["nodes"] = json!([]);
    let nodes = nodes(&job, wanted.as_ref())
        .map(|node| rows::node(node, &fields, &theme))
        .collect();
    page(response, nodes, offset, limit, budget, &scope)
}

fn request(req: &Request) -> Result<SceneRequest> {
    let (Some(frame_id), Some(revision), Some(viewport)) =
        (&req.frame_id, req.revision, &req.viewport)
    else {
        return Err(ApiError::invalid(
            "revision, frameId and viewport are required",
        ));
    };
    let or_default = |name: &Option<String>| name.clone().unwrap_or_else(|| "default".into());
    Ok(SceneRequest {
        frame_id: frame_id.clone(),
        revision,
        width: viewport.width,
        height: viewport.height,
        theme: or_default(&req.theme),
        state: or_default(&req.state),
        scale: 1.0,
    })
}

/// The size of the job's PNG when it was rendered at another scale than 1: rows, which are in
/// frame pixels, do not lie on it as they are.
fn scaled(job: &Value) -> Option<Value> {
    let (image, frame) = (job.get("image")?, &job["scene"]["provenance"]["viewport"]);
    let full = |side: &str| image[side].as_f64() == frame[side].as_f64().map(f64::ceil);
    let same = full("width") && full("height");
    (!same).then(|| json!({"width":image["width"],"height":image["height"]}))
}

/// What the scene was computed from, without what the response states next to it.
fn provenance(job: &Value) -> Value {
    let mut provenance = job["scene"]["provenance"].clone();
    if let Some(fields) = provenance.as_object_mut() {
        for repeated in ["projectId", "revision", "sourceSceneKey"] {
            fields.remove(repeated);
        }
    }
    provenance
}
