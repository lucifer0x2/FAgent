//! `export_nodes` `preview` (MCP only): the ready nodes' PNGs side by side in one small PNG, sent
//! as image content next to the usual result. It is drawn from the finished export files, so a
//! first, repeated or cached export previews the same, and it never changes what was exported.
//! Files are decoded one at a time, row by row, onto a sheet of at most 2048×2048 pixels.
mod plan;
use crate::{
    error::{ApiError, Result},
    jobs::ExportFile,
    state::AppState,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use fagent_paint_core::{RenderError, Sheet, PNG_BYTES_EXCEEDED};
use plan::{File, Plan};
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::{json, Value};
use tokio::sync::{Semaphore, SemaphorePermit};

/// Largest preview PNG, before base64.
const MAX_BYTES: usize = 2 * 1024 * 1024;
/// What each side keeps when a preview PNG passes [`MAX_BYTES`].
const STEP: f64 = 0.75;
/// One preview is drawn at a time, so concurrent calls do not add up their sheets.
static LANE: Semaphore = Semaphore::const_new(1);

/// The MCP `export_nodes` call: the exports, plus the image when `preview` asks for one.
pub(crate) async fn call(state: &AppState, mut args: Value) -> Result<CallToolResult> {
    let preview = args.as_object_mut().and_then(|a| a.remove("preview"));
    let mut answer = super::export_nodes(state, args).await?;
    let mut image = None;
    if let Some(edge) = preview.as_ref().and_then(Value::as_u64) {
        // The exports are done and stay the deliverable, so a preview never fails the call.
        match draw(state, &answer["exports"], edge as u32).await {
            Ok(Some((about, png))) => {
                answer["preview"] = about;
                image = Some(ContentBlock::image(STANDARD.encode(png), "image/png"));
            }
            Ok(None) => {}
            Err(error) => answer["preview"] = error.value(),
        }
    }
    let mut result = CallToolResult::structured(answer);
    result.content.extend(image);
    Ok(result)
}

/// A ready node and its PNG files.
struct Picture {
    node_id: Value,
    files: Vec<(File, ExportFile)>,
}

/// The preview's metadata and PNG, or `None` when no node has a PNG to show.
async fn draw(state: &AppState, exports: &Value, edge: u32) -> Result<Option<(Value, Vec<u8>)>> {
    let pictures = pictures(state, exports).await;
    if pictures.is_empty() {
        return Ok(None);
    }
    let sizes: Vec<Vec<File>> = pictures
        .iter()
        .map(|p| p.files.iter().map(|(size, _)| *size).collect())
        .collect();
    let plan = Plan::new(&sizes, edge);
    let node_ids: Vec<Value> = pictures.iter().map(|p| p.node_id.clone()).collect();
    // Keep only the file each node is drawn from.
    let files: Vec<ExportFile> = pictures
        .into_iter()
        .zip(&plan.places)
        .map(|(mut picture, place)| picture.files.swap_remove(place.file).1)
        .collect();

    let lane = LANE.acquire().await.map_err(|_| failed())?;
    let mut sheet = (Sheet::new(plan.width, plan.height), lane);
    for (file, place) in files.into_iter().zip(&plan.places) {
        let cell = place.cell;
        sheet = blocking(sheet, move |sheet| sheet.draw_png(&file.bytes, cell))
            .await?
            .1;
    }
    let (sent, _) = blocking(sheet, |sheet| encode(sheet)).await?;
    let (width, height) = sent.size;
    let scale = (plan.scale * sent.factor * 1e6).round() / 1e6;
    let about = json!({"width":width,"height":height,"scale":scale,"nodeIds":node_ids});
    Ok(Some((about, sent.png)))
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
            let side = |key: &str| meta[key].as_u64().and_then(|n| u32::try_from(n).ok());
            let (Some(scale), Some(width), Some(height)) =
                (meta["scale"].as_f64(), side("width"), side("height"))
            else {
                continue; // An SVG has no scale.
            };
            if let Ok(file) = state.jobs.file(job, index).await {
                files.push((
                    File {
                        scale,
                        width,
                        height,
                    },
                    file,
                ));
            }
        }
        if !files.is_empty() {
            let node_id = item["nodeId"].clone();
            pictures.push(Picture { node_id, files });
        }
    }
    pictures
}

type Held = (Sheet, SemaphorePermit<'static>);

/// Runs one step off the async threads. The step owns the sheet and the lane, so both are
/// released only when it ends, even if the call is dropped meanwhile.
async fn blocking<T: Send + 'static>(
    mut held: Held,
    step: impl FnOnce(&mut Sheet) -> std::result::Result<T, RenderError> + Send + 'static,
) -> Result<(T, Held)> {
    tokio::task::spawn_blocking(move || step(&mut held.0).map(|value| (value, held)))
        .await
        .map_err(|_| failed())?
        .map_err(|error| ApiError::new(&error.code, &error.message))
}

/// A sheet as sent: its PNG, size and the factor it was reduced by.
struct Encoded {
    png: Vec<u8>,
    size: (u32, u32),
    factor: f64,
}

/// Encodes a sheet. A PNG over [`MAX_BYTES`] is redrawn from the sheet at 3/4, then 9/16 and so
/// on of its size, until it fits.
fn encode(sheet: &Sheet) -> std::result::Result<Encoded, RenderError> {
    let (width, height) = sheet.size();
    let (mut size, mut factor) = ((width, height), 1.0);
    let mut encoded = sheet.encode(MAX_BYTES);
    while matches!(&encoded, Err(e) if e.message == PNG_BYTES_EXCEEDED) {
        factor *= STEP;
        let side = |full: u32| ((f64::from(full) * factor).round() as u32).max(1);
        size = (side(width), side(height));
        encoded = sheet.shrunk(size.0, size.1)?.encode(MAX_BYTES);
    }
    Ok(Encoded {
        png: encoded?,
        size,
        factor,
    })
}

fn failed() -> ApiError {
    ApiError::new("INTERNAL_ERROR", "Preview task failed")
}

#[cfg(test)]
#[path = "preview_tests.rs"]
mod tests;
