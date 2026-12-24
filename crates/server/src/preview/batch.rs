//! `apply_batch` and `apply_batch_file` `preview` (MCP only): after the commit, one image of the
//! root frames the batch changed, rendered from exactly the committed revision at their
//! authored size. The commit is done before the first pixel and its result never changes:
//! whatever happens to the picture is told in `preview`.
use super::{draw, frames, result, File, Picture};
use crate::{
    domain,
    error::{ApiError, Result},
    export::Source,
    jobs::{SceneRequest, MAX_WAIT_MS},
    reads,
    settle::settle,
    state::AppState,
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
    let (mut answer, targets) = domain::run(state, name, args).await?;
    // The picture needs every changed ID, so a long list is summarized only after it.
    let (about, png) = look(state, before, &answer, edge as u32).await;
    if let Some(targets) = targets {
        targets.summarize(state, &mut answer).await;
    }
    answer["preview"] = about;
    Ok(result(answer, png))
}

/// The `preview` field for the batch result `done`, and the picture when there is one.
async fn look(
    state: &AppState,
    before: Option<SharedSnapshot>,
    done: &Value,
    edge: u32,
) -> (Value, Option<Vec<u8>>) {
    let Some(revision) = done["committedRevision"].as_u64() else {
        let error = ApiError::new(
            "PREVIEW_UNAVAILABLE",
            "A dry run commits nothing, so there is no revision to show; send the batch without dryRun",
        );
        return (error.value(), None);
    };
    let (mut about, png) = match show(state, before, done, revision, edge).await {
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
) -> Result<(Value, Option<Vec<u8>>)> {
    let project = done["projectId"].as_str().unwrap_or_default();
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
    let (after, frames) = tokio::task::spawn_blocking(move || {
        let frames = frames::changed(before.as_ref(), &after, &ids);
        (after, frames)
    })
    .await
    .map_err(|_| ApiError::new("INTERNAL_ERROR", "Preview task failed"))?;

    let mut omitted = Vec::new();
    let mut requests = Vec::new();
    let source = Source::new(&after, "default")?;
    for frame in frames? {
        let room = requests.len() < MAX_FRAMES;
        // A component master may have no size of its own; its instances show it.
        match room.then(|| source.resolve(&frame, "default", None)) {
            Some(Ok((request, _))) => requests.push(request),
            _ => omitted.push(frame),
        }
    }
    let mut looked = render(state, &after, requests).await;
    let mut about = json!({"nodeIds":[]});
    let mut png = None;
    if !looked.pictures.is_empty() {
        match draw(std::mem::take(&mut looked.pictures), edge).await {
            Ok(preview) => {
                about = preview.about;
                png = Some(preview.png);
            }
            Err(error) => about["error"] = error.value()["error"].clone(),
        }
    }
    for (key, list) in [("pending", looked.pending), ("failed", looked.failed)] {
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

/// What became of each requested frame, in request order.
#[derive(Default)]
struct Looked {
    pictures: Vec<Picture>,
    pending: Vec<Value>,
    failed: Vec<Value>,
}

/// Renders every frame, waiting at most `MAX_WAIT_MS` for all of them together. The jobs are
/// those of `render_frame` at this revision, so the prerenders of the commit are taken over.
async fn render(state: &AppState, shared: &SharedSnapshot, requests: Vec<SceneRequest>) -> Looked {
    let deadline = Instant::now() + Duration::from_millis(MAX_WAIT_MS);
    let mut first = Vec::with_capacity(requests.len());
    for request in &requests {
        first.push(state.jobs.enqueue_shared(shared, request.clone()).await);
    }
    let mut looked = Looked::default();
    let left = || deadline.saturating_duration_since(Instant::now());
    for (request, job) in requests.into_iter().zip(first) {
        let enqueue = || state.jobs.enqueue_shared(shared, request.clone());
        let waited = match job {
            Ok(job) if job["status"] == "pending" => {
                let id = job["jobId"].as_str().unwrap_or_default();
                state.jobs.wait(id, left(), state.shutting_down()).await
            }
            job => job,
        };
        let job = match waited {
            // The queue was full, or the record is gone again: the frames waited for since
            // then have made room.
            Err(e) if matches!(e.0.code.as_str(), "QUEUE_FULL" | "JOB_NOT_FOUND") => {
                settle(state, left().as_millis() as u64, enqueue).await
            }
            job => job,
        };
        looked.add(state, request.frame_id, job).await;
    }
    looked
}

impl Looked {
    async fn add(&mut self, state: &AppState, frame: String, job: Result<Value>) {
        let picture = match job {
            Ok(job) if job["status"] == "pending" => return self.pending.push(json!(frame)),
            Ok(job) => match job.get("error") {
                // Not computed, or computed without a PNG.
                Some(error) => Err(error.clone()),
                None => {
                    let picture = picture(state, &frame, &job).await;
                    picture.map_err(|e| e.value()["error"].clone())
                }
            },
            Err(error) => Err(error.value()["error"].clone()),
        };
        match picture {
            Ok(picture) => self.pictures.push(picture),
            Err(error) => self.failed.push(json!({"nodeId":frame,"error":error})),
        }
    }
}

/// A ready render of `frame` at scale 1.
async fn picture(state: &AppState, frame: &str, job: &Value) -> Result<Picture> {
    let id = job["jobId"].as_str().unwrap_or_default();
    let png = state.jobs.image(id).await?;
    let mut meta = job["image"].clone();
    meta["scale"] = json!(1);
    let size = File::of(&meta).ok_or_else(|| ApiError::new("WORKER_FAILED", "Not a PNG"))?;
    Ok(Picture {
        node_id: frame.to_owned(),
        files: vec![(size, png.into())],
        warnings: state.jobs.warnings(id, frame).await,
    })
}

#[cfg(test)]
#[path = "batch_tests.rs"]
mod tests;
