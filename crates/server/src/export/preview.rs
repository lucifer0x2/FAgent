//! `export_nodes` `preview` (MCP only): the ready nodes' PNGs in one small PNG next to the usual
//! result. It is drawn from the finished export files, so a first, repeated or cached export
//! previews the same, and it never changes what was exported.
use crate::{
    error::Result,
    preview::{self, File, Picture},
    state::AppState,
};
use rmcp::model::CallToolResult;
use serde_json::Value;

/// The MCP `export_nodes` call: the exports, plus the image when `preview` asks for one.
pub(crate) async fn call(state: &AppState, mut args: Value) -> Result<CallToolResult> {
    let edge = args.as_object_mut().and_then(|a| a.remove("preview"));
    let mut answer = super::export_nodes(state, args).await?;
    let mut png = None;
    if let Some(edge) = edge.as_ref().and_then(Value::as_u64) {
        let pictures = pictures(state, &answer["exports"]).await;
        if !pictures.is_empty() {
            // The exports are done and stay the deliverable, so a preview never fails the call.
            match preview::draw(pictures, edge as u32).await {
                Ok(preview) => {
                    answer["preview"] = preview.about;
                    png = Some(preview.png);
                }
                Err(error) => answer["preview"] = error.value(),
            }
        }
    }
    Ok(preview::result(answer, png))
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
