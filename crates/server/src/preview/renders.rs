//! The frames of a batch preview: rendered together, then drawn on one sheet. Neither starts
//! after the deadline of the call. While a call waits it holds no PNG, scene or project, so
//! many can wait at once.
use super::{draw, turn, File, Picture, Preview};
use crate::{
    error::{ApiError, Result},
    jobs::{Prepared, SceneRequest},
    reads::{self, REBUILDS},
    settle::settle,
    state::AppState,
};
use futures_util::future::join_all;
use serde_json::{json, Value};
use tokio::{
    sync::SemaphorePermit,
    time::{timeout_at, Instant},
};

/// The right to hold the revisions a preview compares and renders: a replay rebuilds two past
/// ones, so previews take turns with every other render of a past revision.
pub(super) struct Reading {
    _reader: SemaphorePermit<'static>,
}

impl Reading {
    /// Fails when the turn does not come until `deadline`.
    pub(super) async fn turn(deadline: Instant) -> Result<Self> {
        match timeout_at(deadline, REBUILDS.acquire()).await {
            Ok(reader) => Ok(Self {
                _reader: reader.expect("the turns are never closed"),
            }),
            Err(_) => Err(ApiError::new(
                "PREVIEW_UNAVAILABLE",
                "Other previews took all the time this one could wait; ask export_nodes for the frames with preview and this revision",
            )),
        }
    }
}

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

/// A frame of a preview, prepared from its revision or with the error that stopped it.
pub(super) type Render = (SceneRequest, Result<Prepared>);

/// The frames of a preview and what became of asking for each.
pub(super) struct Asked(pub Vec<(SceneRequest, Result<Fate>)>);

impl Asked {
    /// Asks for every one of `renders`. The jobs are those of `render_frame` at this revision,
    /// so the prerenders of the commit are taken over.
    pub(super) async fn of(state: &AppState, renders: Vec<Render>) -> Self {
        let mut asked = Vec::with_capacity(renders.len());
        for (request, prepared) in renders {
            let job = match prepared {
                Ok(prepared) => state.jobs.enqueue_prepared(prepared).await,
                Err(error) => Err(error),
            };
            asked.push((request, job.map(|job| Fate::of(&job))));
        }
        Self(asked)
    }

    /// Waits for all of them together until `deadline`. The few frames that have to be asked for
    /// again read the project once more, in a turn of their own.
    pub(super) async fn wait(self, state: &AppState, project: &str, deadline: Instant) -> Renders {
        let left = || deadline.saturating_duration_since(Instant::now());
        let frames = self.0.into_iter().map(|(request, fate)| async move {
            let mut fate = match fate {
                Ok(Fate::Pending(id)) => {
                    let job = state.jobs.wait(&id, left(), state.shutting_down()).await;
                    job.map(|job| Fate::of(&job))
                }
                fate => fate,
            };
            let enqueue = || async {
                let _reading = Reading::turn(deadline).await?;
                // Others may have been faster: then there is nothing to read the project for.
                if !state.jobs.has_room().await {
                    return Err(ApiError::new("QUEUE_FULL", "Render queue is full"));
                }
                let shared = reads::shared_at(state, project, request.revision).await?;
                state.jobs.enqueue_shared(shared, request.clone()).await
            };
            // The queue was full, or the record is gone again.
            while matches!(&fate, Err(e) if lost(e))
                && state.jobs.room(deadline, state.shutting_down()).await
            {
                let job = settle(state, left().as_millis() as u64, enqueue).await;
                fate = job.map(|job| Fate::of(&job));
            }
            let fate = match fate {
                Err(e) if lost(&e) => Fate::Pending(String::new()),
                fate => fate.unwrap_or_else(Fate::from),
            };
            (request.frame_id, fate)
        });
        Renders(join_all(frames).await)
    }
}

/// Whether a frame has no job only because of the other calls: asked for again it gets one.
fn lost(error: &ApiError) -> bool {
    matches!(
        error.0.code.as_str(),
        "QUEUE_FULL" | "JOB_NOT_FOUND" | "PREVIEW_UNAVAILABLE"
    )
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
