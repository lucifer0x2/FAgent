//! The frames of a batch preview: rendered together, then drawn on one sheet, both within one
//! deadline. While a call waits it holds no PNG, scene or project, so many can wait at once.
use super::{draw, turn, File, Picture, Preview};
use crate::{
    error::{ApiError, Result},
    jobs::SceneRequest,
    reads,
    settle::settle,
    state::AppState,
};
use fagent_storage::SharedSnapshot;
use serde_json::{json, Value};
use tokio::time::{timeout_at, Instant};

/// What became of a frame: all a call keeps of its job record, which holds the whole scene.
pub(super) enum Fate {
    /// The job and the size of its PNG.
    Ready(String, File),
    /// The job, which goes on.
    Pending(String),
    /// The error.
    Failed(Value),
}

impl Fate {
    fn of(job: &Value) -> Self {
        let id = job["jobId"].as_str().unwrap_or_default().to_owned();
        if job["status"] == "pending" {
            return Self::Pending(id);
        }
        // Not computed, or computed without a PNG.
        if let Some(error) = job.get("error") {
            return Self::Failed(error.clone());
        }
        let mut meta = job["image"].clone();
        meta["scale"] = json!(1);
        match File::of(&meta) {
            Some(size) => Self::Ready(id, size),
            None => ApiError::new("WORKER_FAILED", "Not a PNG").into(),
        }
    }
}

impl From<ApiError> for Fate {
    fn from(error: ApiError) -> Self {
        Self::Failed(error.value()["error"].clone())
    }
}

/// Every requested frame, in request order.
pub(super) struct Renders(pub Vec<(String, Fate)>);

/// Renders every frame of `shared`, waiting for all of them together until `deadline`. The jobs
/// are those of `render_frame` at this revision, so the prerenders of the commit are taken over.
pub(super) async fn render(
    state: &AppState,
    project: &str,
    shared: SharedSnapshot,
    requests: Vec<SceneRequest>,
    deadline: Instant,
) -> Renders {
    let mut first = Vec::with_capacity(requests.len());
    for request in &requests {
        let job = state.jobs.enqueue_shared(&shared, request.clone()).await;
        first.push(job.map(|job| Fate::of(&job)));
    }
    // A past revision is a copy of the whole project; the few frames asked for again read it
    // once more.
    drop(shared);
    let mut renders = Vec::with_capacity(requests.len());
    let left = || deadline.saturating_duration_since(Instant::now());
    for (request, fate) in requests.into_iter().zip(first) {
        let waited = match fate {
            Ok(Fate::Pending(id)) => {
                let job = state.jobs.wait(&id, left(), state.shutting_down()).await;
                job.map(|job| Fate::of(&job))
            }
            fate => fate,
        };
        let enqueue = || async {
            let shared = reads::shared_at(state, project, request.revision).await?;
            state.jobs.enqueue_shared(&shared, request.clone()).await
        };
        let fate = match waited {
            // The queue was full, or the record is gone again: the frames waited for since
            // then have made room.
            Err(e) if matches!(e.0.code.as_str(), "QUEUE_FULL" | "JOB_NOT_FOUND") => {
                let job = settle(state, left().as_millis() as u64, enqueue).await;
                job.map(|job| Fate::of(&job))
            }
            fate => fate,
        };
        renders.push((request.frame_id, fate.unwrap_or_else(Fate::from)));
    }
    Renders(renders)
}

impl Renders {
    /// Draws the ready frames, `None` when there is none. A call whose turn has not come at
    /// `deadline`, because others are drawing, does not wait on: its frames count as pending.
    pub(super) async fn picture(
        &mut self,
        state: &AppState,
        edge: u32,
        deadline: Instant,
    ) -> Option<Result<Preview>> {
        let ready = |(_, fate): &(String, Fate)| matches!(fate, Fate::Ready(..));
        if !self.0.iter().any(ready) {
            return None;
        }
        let turn = timeout_at(deadline, turn()).await.ok();
        let mut pictures = Vec::new();
        for (frame, fate) in &mut self.0 {
            let Fate::Ready(id, size) = fate else {
                continue;
            };
            if turn.is_none() {
                *fate = Fate::Pending(std::mem::take(id));
                continue;
            }
            match state.jobs.image(id).await {
                Ok(png) => pictures.push(Picture {
                    node_id: frame.clone(),
                    files: vec![(*size, png)],
                    warnings: state.jobs.warnings(id, frame).await,
                }),
                // Other jobs took the place of its record meanwhile.
                Err(e) if e.0.code == "JOB_NOT_FOUND" => {
                    *fate = Fate::Pending(std::mem::take(id));
                }
                Err(error) => *fate = error.into(),
            }
        }
        match turn {
            Some(turn) if !pictures.is_empty() => Some(draw(turn, pictures, edge).await),
            _ => None,
        }
    }
}
