//! `apply_batch` and `apply_batch_file` `preview` (MCP only): after the commit, one image of the
//! root frames the batch changed, rendered from exactly the committed revision at their
//! authored size. The commit is done before the first pixel and its result never changes:
//! whatever happens to the picture is told in `preview`.
use super::{
    frames,
    renders::{Asked, Fate, Reading, Render},
    result,
};
use crate::{
    domain,
    error::{ApiError, Result},
    export::Source,
    jobs::MAX_WAIT_MS,
    reads,
    state::{AppState, Config},
};
use fagent_storage::SharedSnapshot;
use rmcp::model::CallToolResult;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::time::Instant;

/// Frames in one picture, as many as `export_nodes` takes nodes and the queue holds renders.
const MAX_FRAMES: usize = 8;
/// Changed frames without a picture that are named; `omittedCount` counts them all.
const MAX_NAMED: usize = 20;

/// The MCP call of a batch tool: its result, plus the image when `preview` asks for one.
pub(crate) async fn call(state: &AppState, name: &str, mut args: Value) -> Result<CallToolResult> {
    let edge = args.as_object_mut().and_then(|a| a.remove("preview"));
    let Some(edge) = edge.as_ref().and_then(Value::as_u64) else {
        let answer = domain::mutate_for_client(state, name, args).await?;
        return Ok(CallToolResult::structured(answer));
    };
    // Usually the revision the batch is applied to, which tells which frames lose nodes. A
    // project that cannot be read here fails the batch below with its own error.
    let project = args["projectId"].as_str().unwrap_or_default().to_owned();
    let before = state
        .db(move |store| Ok(store.reader_snapshot(&project)?.shared))
        .await
        .ok();
    let done = domain::run(state, name, args).await?;
    let deadline = done.at + Duration::from_millis(MAX_WAIT_MS);
    let mut answer = done.result;
    // The picture needs every changed ID, so a long list is summarized only after it.
    let (about, png) = look(state, before, &answer, edge as u32, deadline).await;
    if let Some(summary) = done.summary {
        summary.apply(&mut answer);
    }
    answer["preview"] = about;
    Ok(result(answer, png))
}

/// The `preview` field for the batch result `done`, and the picture when there is one. What
/// cannot be drawn from `deadline` on is left out.
async fn look(
    state: &AppState,
    before: Option<SharedSnapshot>,
    done: &Value,
    edge: u32,
    deadline: Instant,
) -> (Value, Option<Vec<u8>>) {
    let Some(revision) = done["committedRevision"].as_u64() else {
        let error = ApiError::new(
            "PREVIEW_UNAVAILABLE",
            "A dry run commits nothing, so there is no revision to show; send the batch without dryRun",
        );
        return (error.value(), None);
    };
    let (mut about, png) = match show(state, before, done, revision, edge, deadline).await {
        Ok(shown) => shown,
        Err(error) => (error.value(), None),
    };
    about["revision"] = json!(revision);
    (about, png)
}

async fn show(
    state: &AppState,
    before: Option<SharedSnapshot>,
    done: &Value,
    revision: u64,
    edge: u32,
    deadline: Instant,
) -> Result<(Value, Option<Vec<u8>>)> {
    let project = done["projectId"].as_str().unwrap_or_default();
    let reading = Reading::turn(deadline).await?;
    let after = reads::shared_at(state, project, revision).await?;
    // Only the revision right under the commit differs from it by this batch alone. What was
    // read before the batch is another one after a concurrent commit, and for a replay.
    let under = revision.saturating_sub(1);
    let before = match before.filter(|b| b.snapshot.revision == under) {
        None => reads::shared_at(state, project, under).await.ok(),
        before => before,
    };
    let compared = before.is_some();
    let ids: Vec<String> = serde_json::from_value(done["changedIds"].clone()).unwrap_or_default();
    // All that needs the two revisions, off the async threads: a past one is validated as a
    // whole, and both are let go with this step.
    let config = state.config.clone();
    let renders = tokio::task::spawn_blocking(move || {
        let frames = frames::changed(before.as_ref(), &after, &ids)?;
        renders(&after, frames, &config)
    });
    let failed = |_| ApiError::new("INTERNAL_ERROR", "Preview task failed");
    let (renders, mut omitted) = renders.await.map_err(failed)??;
    let asked = Asked::of(state, renders).await;
    drop(reading);
    let mut renders = asked.wait(state, project, deadline).await;
    let mut about = json!({"nodeIds":[]});
    let mut png = None;
    match renders.picture(state, edge, deadline).await {
        Some(Ok(preview)) => {
            about = preview.about;
            png = Some(preview.png);
        }
        Some(Err(error)) => about["error"] = error.value()["error"].clone(),
        None => {}
    }
    let (mut pending, mut failed) = (Vec::new(), Vec::new());
    for (frame, fate) in renders.0 {
        match fate {
            Fate::Ready(..) => {}
            Fate::Pending(_) => pending.push(json!(frame)),
            Fate::Failed(error) => failed.push(json!({"nodeId":frame,"error":error})),
        }
    }
    for (key, list) in [("pending", pending), ("failed", failed)] {
        if !list.is_empty() {
            about[key] = json!(list);
        }
    }
    if !omitted.is_empty() {
        if omitted.len() > MAX_NAMED {
            about["omittedCount"] = json!(omitted.len());
            omitted.truncate(MAX_NAMED);
        }
        about["omitted"] = json!(omitted);
    }
    if !compared {
        about["incomplete"] = json!(format!("Revision {under} cannot be read to compare with: a frame that only lost nodes is missing here, and one listed may look as before"));
    }
    Ok((about, png))
}

/// The renders of the first [`MAX_FRAMES`] `frames` at their authored size, from one view of the
/// project, and the frames without one.
fn renders(
    after: &SharedSnapshot,
    frames: Vec<String>,
    config: &Config,
) -> Result<(Vec<Render>, Vec<String>)> {
    let source = Source::viewed(after, "default")?;
    let (mut renders, mut omitted) = (Vec::new(), Vec::new());
    for frame in frames {
        let room = renders.len() < MAX_FRAMES;
        // A component master may have no size of its own; its instances show it.
        match room.then(|| source.resolve(&frame, "default", None)) {
            Some(Ok((request, _))) => {
                let prepared = source.prepare(request.clone(), config);
                renders.push((request, prepared));
            }
            _ => omitted.push(frame),
        }
    }
    Ok((renders, omitted))
}

#[cfg(test)]
#[path = "batch_tests.rs"]
mod tests;
