//! `export_nodes` `preview` (MCP only): the ready nodes' PNGs in one small PNG next to the usual
//! result. It is drawn from the finished export files, so a first, repeated or cached export
//! previews the same, and it never changes what was exported.
use crate::{
    error::{ApiError, Result},
    jobs::MAX_WAIT_MS,
    preview::{self, File, Picture, Preview},
    state::AppState,
};
use rmcp::model::CallToolResult;
use serde_json::Value;
use std::time::Duration;
use tokio::time::timeout;

/// The MCP `export_nodes` call: the exports, plus the image when `preview` asks for one.
pub(crate) async fn call(state: &AppState, mut args: Value) -> Result<CallToolResult> {
    let edge = args.as_object_mut().and_then(|a| a.remove("preview"));
    let mut answer = super::export_nodes(state, args).await?;
    let mut png = None;
    if let Some(edge) = edge.as_ref().and_then(Value::as_u64) {
        // The exports are done and stay the deliverable, so a preview never fails the call.
        match look(state, &answer["exports"], edge as u32, TURN).await {
            Ok(Some(preview)) => {
                answer["preview"] = preview.about;
                png = Some(preview.png);
            }
            Ok(None) => {}
            Err(error) => answer["preview"] = error.value(),
        }
    }
    Ok(preview::result(answer, png))
}

/// How long a call waits for its turn once its exports are done.
const TURN: Duration = Duration::from_millis(MAX_WAIT_MS);

async fn look(
    state: &AppState,
    exports: &Value,
    edge: u32,
    turn: Duration,
) -> Result<Option<Preview>> {
    let ready = |item: &Value| item["status"] == "ready";
    if !exports.as_array().is_some_and(|all| all.iter().any(ready)) {
        return Ok(None);
    }
    let turn = timeout(turn, preview::turn()).await;
    let turn = turn.map_err(|_| ApiError::new(
        "PREVIEW_UNAVAILABLE",
        "Other previews took all the time this one could wait; repeat the same call: its exports are ready",
    ))?;
    let pictures = pictures(state, exports).await;
    if pictures.is_empty() {
        return Ok(None);
    }
    preview::draw(turn, pictures, edge).await.map(Some)
}

/// Ready nodes in request order. A node with only SVG files, or whose files were already
/// evicted, has nothing to draw and is left out like a pending or failed one.
async fn pictures(state: &AppState, exports: &Value) -> Vec<Picture> {
    let mut pictures = Vec::new();
    for item in exports.as_array().into_iter().flatten() {
        let mut files = Vec::new();
        let job = item["jobId"].as_str().unwrap_or_default();
        let ready = item["files"]
            .as_array()
            .filter(|_| item["status"] == "ready");
        for (index, meta) in ready.into_iter().flatten().enumerate() {
            let Some(size) = File::of(meta) else {
                continue; // An SVG has no scale.
            };
            if let Ok(file) = state.jobs.file(job, index).await {
                files.push((size, file.bytes));
            }
        }
        if !files.is_empty() {
            let node_id = item["nodeId"].as_str().unwrap_or_default().to_owned();
            let warnings = state.jobs.warnings(job, &node_id).await;
            pictures.push(Picture {
                node_id,
                files,
                warnings,
            });
        }
    }
    pictures
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Config;
    use fagent_storage::Store;
    use serde_json::json;

    /// Others are drawing for longer than the call may wait: the exports it has are not held
    /// back for the picture.
    #[tokio::test]
    async fn a_preview_does_not_wait_for_its_turn_without_an_end() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open(root.path()).unwrap();
        let state = AppState::new(store, Config::new(root.path().into(), 0));
        let exports = json!([{"nodeId":"a","jobId":"job_gone","status":"ready","files":[]}]);
        let others = preview::turn().await;
        let short = Duration::from_millis(50);
        let error = look(&state, &exports, 256, short).await.err().unwrap();
        assert_eq!(error.0.code, "PREVIEW_UNAVAILABLE");
        drop(others);
        // In its turn it finds that there is nothing to draw.
        assert!(look(&state, &exports, 256, TURN).await.unwrap().is_none());
    }
}
