//! One small PNG of several nodes, sent as image content next to a tool's usual result: the
//! ready files of `export_nodes`, or the root frames a batch changed (`batch`). Pictures stand
//! side by side on a sheet of at most 2048×2048 pixels, decoded one at a time, row by row.
pub(crate) mod batch;
mod frames;
mod plan;
mod renders;
use crate::{
    error::{ApiError, Result},
    text_diagnostics::{report_shown, Warnings},
};
use axum::body::Bytes;
use base64::{engine::general_purpose::STANDARD, Engine};
use fagent_paint_core::{RenderError, Sheet, PNG_BYTES_EXCEEDED};
pub(crate) use plan::File;
use plan::Plan;
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::{json, Value};
use tokio::sync::{Semaphore, SemaphorePermit};

/// Largest preview PNG, before base64.
const MAX_BYTES: usize = 2 * 1024 * 1024;
/// What each side keeps when a preview PNG passes [`MAX_BYTES`].
const STEP: f64 = 0.75;
/// Behind the pictures. Some clients show transparency as white, where the edge of a white
/// screen disappears; a mid gray separates light and dark screens alike and is no design.
const BACKGROUND: [u8; 3] = [128, 128, 128];
/// One preview is drawn at a time, so concurrent calls do not add up their sheets.
static LANE: Semaphore = Semaphore::const_new(1);

/// The right to draw the next preview. Whoever waits for it holds no PNG yet: they are fetched
/// only in the turn, so any number of waiting calls adds nothing.
pub(crate) struct Turn {
    _lane: SemaphorePermit<'static>,
}

pub(crate) async fn turn() -> Turn {
    let lane = LANE.acquire().await;
    Turn {
        _lane: lane.expect("the lane is never closed"),
    }
}

/// A node and the PNGs it can be drawn from, at least one.
pub(crate) struct Picture {
    pub node_id: String,
    pub files: Vec<(File, Bytes)>,
    /// Warnings about what the PNGs show; `None` when they are not known.
    pub warnings: Option<Warnings>,
}

/// A preview's metadata and its PNG.
pub(crate) struct Preview {
    pub about: Value,
    pub png: Vec<u8>,
}

/// The tool result of `answer` with the image after its text block.
pub(crate) fn result(answer: Value, png: Option<Vec<u8>>) -> CallToolResult {
    let mut result = CallToolResult::structured(answer);
    let image = png.map(|png| ContentBlock::image(STANDARD.encode(png), "image/png"));
    result.content.extend(image);
    result
}

/// `pictures`, at least one, left to right with the longest edge at most `edge`.
pub(crate) async fn draw(turn: Turn, pictures: Vec<Picture>, edge: u32) -> Result<Preview> {
    let sizes: Vec<Vec<File>> = pictures
        .iter()
        .map(|p| p.files.iter().map(|(size, _)| *size).collect())
        .collect();
    let plan = Plan::new(&sizes, edge);
    let node_ids: Vec<String> = pictures.iter().map(|p| p.node_id.clone()).collect();
    let warnings = pictures
        .iter()
        .map(|p| (p.node_id.as_str(), p.warnings.as_ref()));
    let warnings = report_shown(warnings.collect());
    // Keep only the file each node is drawn from.
    let files: Vec<Bytes> = pictures
        .into_iter()
        .zip(&plan.places)
        .map(|(mut picture, place)| picture.files.swap_remove(place.file).1)
        .collect();

    let mut sheet = (Sheet::new(plan.width, plan.height), turn);
    for (file, place) in files.into_iter().zip(&plan.places) {
        let cell = place.cell;
        sheet = blocking(sheet, move |sheet| sheet.draw_png(&file, cell))
            .await?
            .1;
    }
    let finish = |sheet: &mut Sheet| {
        sheet.over(BACKGROUND);
        encode(sheet)
    };
    let (sent, _) = blocking(sheet, finish).await?;
    let (width, height) = sent.size;
    let scale = (plan.scale * sent.factor * 1e6).round() / 1e6;
    let about =
        json!({"width":width,"height":height,"scale":scale,"nodeIds":node_ids,"warnings":warnings});
    Ok(Preview {
        about,
        png: sent.png,
    })
}

type Held = (Sheet, Turn);

/// Runs one step off the async threads. The step owns the sheet and the turn, so both are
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
mod tests;
