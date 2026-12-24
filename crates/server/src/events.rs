use crate::{
    error::{ApiError, Result},
    event_visibility::{self, LiveEvent},
    public_viewer::{self, Listener},
    state::AppState,
    viewer_origin::Origin,
    workspace_events::{classify, Hint, Signal},
};
use axum::{
    extract::{Path, Query, State},
    http::HeaderMap,
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse,
    },
};
use futures_util::{Stream, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::broadcast;

/// One message of a project's live stream, before it becomes an SSE event (`events`) or a
/// change for the in-process viewer (`embed::LocalViewer`).
pub(crate) enum ProjectEvent {
    Commit {
        revision: u64,
        changed_ids: Vec<String>,
    },
    /// The stream ends here: the client reloads at `revision`.
    Reset {
        revision: u64,
        reason: &'static str,
    },
    Hint(Hint),
}

/// Where a project stream begins.
pub(crate) enum Start {
    After(u64),
    /// The client's cursor names another project or a future revision; the current revision.
    Reset(u64),
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    cursor: Option<String>,
}
pub async fn events(
    State(state): State<AppState>,
    Path(project): Path<String>,
    origin: Origin,
    listener: Listener,
    query: std::result::Result<Query<Cursor>, axum::extract::rejection::QueryRejection>,
    headers: HeaderMap,
) -> Result<impl IntoResponse> {
    public_viewer::admit_stream(&listener)?;
    let query = query
        .map_err(|_| ApiError::invalid("Invalid events query"))?
        .0;
    // Subscription exists before metadata and durable log reads. No DB handle crosses a yield.
    // Only the canonical ID and revision are needed, so no read here loads the whole design.
    let receiver = state.events.subscribe();
    let meta = state.project_meta(project.clone()).await?;
    let (project, opened) = (meta.project_id, meta.revision);
    let public = if origin.is_some() {
        Some(event_visibility::public_projects(&state).await?)
    } else {
        None
    };
    let raw = query.cursor.or_else(|| {
        headers
            .get("last-event-id")
            .and_then(|v| v.to_str().ok())
            .map(String::from)
    });
    let parsed = raw
        .as_ref()
        .and_then(|s| s.rsplit_once(':'))
        .and_then(|(id, r)| r.parse::<u64>().ok().map(|r| (id, r)));
    let invalid = raw.is_some() && parsed.is_none_or(|(id, r)| id != project || r > opened);
    let start = if invalid {
        Start::Reset(opened)
    } else {
        Start::After(parsed.map_or(opened, |(_, r)| r))
    };
    let stream = project_events(state.clone(), receiver, project.clone(), start).map({
        let project = project.clone();
        move |event| live(&project, event)
    });
    Ok(Sse::new(event_visibility::stream(
        state,
        stream,
        Some(project),
        public,
    ))
    .keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(10))
            .text("heartbeat"),
    ))
}

/// The live events of `project` (a canonical ID): commits replayed from the durable log after
/// the start revision, then as they happen, plus workspace hints. `receiver` must be subscribed
/// before the start revision was read, so no commit falls between. Ends after a `Reset` and
/// when the `AppState` shuts down.
pub(crate) fn project_events(
    state: AppState,
    mut receiver: broadcast::Receiver<Value>,
    project: String,
    start: Start,
) -> impl Stream<Item = ProjectEvent> + Send {
    async_stream::stream! {
        let mut cursor = match start {
            Start::After(revision) => revision,
            Start::Reset(revision) => {
                yield ProjectEvent::Reset { revision, reason: "invalid_cursor" };
                return;
            }
        };
        loop {
            let id=project.clone();let from=cursor;
            let replay=state.db(move|s|s.open_project(&id)?.commits_after(from,1000)).await;
            match replay {
                Ok(commits)=> {
                    let full=commits.len()==1000;
                    for commit in commits {
                        if commit.revision != cursor+1 {
                            let revision=state.revision_or(project.clone(),cursor).await;
                            yield ProjectEvent::Reset { revision, reason: "replay_gap" };
                            return;
                        }
                        cursor=commit.revision;
                        yield ProjectEvent::Commit { revision: cursor, changed_ids: commit.changed_ids };
                    }
                    if full {continue;}
                    let current=state.revision_or(project.clone(),cursor).await;
                    if current>cursor {
                        // A commit can race the log read; read once more before concluding a gap.
                        let id=project.clone();let from=cursor;
                        match state.db(move|s|s.open_project(&id)?.commits_after(from,1)).await {
                            Ok(next) if next.first().is_some_and(|c|c.revision==cursor+1)=>continue,
                            _ => {
                                yield ProjectEvent::Reset { revision: current, reason: "replay_gap" };
                                return;
                            }
                        }
                    }
                }
                Err(_)=>{
                    let revision=state.revision_or(project.clone(),cursor).await;
                    yield ProjectEvent::Reset { revision, reason: "replay_unavailable" };
                    return;
                }
            }
            // Broadcast is a wakeup channel; commits always come from the durable ordered log.
            // Only a commit of this project reopens the log. Public delivery separately checks
            // current visibility for both replayed events and workspace hints.
            // A stopping server must not wait for this stream's client to disconnect first.
            loop {
                let next = tokio::select! {
                    biased;
                    _ = state.shutting_down() => return,
                    message = receiver.recv() => message,
                };
                match next {
                    Ok(message)=> match classify(&message, Some(&project)) {
                        Signal::Replay=>break,
                        Signal::Forward(hint)=>yield ProjectEvent::Hint(hint),
                        Signal::Ignore=>{}
                    },
                    Err(broadcast::error::RecvError::Lagged(_))=> {
                        let revision=state.revision_or(project.clone(),cursor).await;
                        yield ProjectEvent::Reset { revision, reason: "buffer_overflow" };
                        return;
                    }
                    Err(_)=>return,
                }
            }
        }
    }
}

/// The SSE event of one project stream message.
fn live(project: &str, event: ProjectEvent) -> LiveEvent {
    match event {
        ProjectEvent::Commit {
            revision,
            changed_ids,
        } => commit_event(
            project,
            revision,
            json!({"projectId":project,"revision":revision,"changedIds":changed_ids}),
        ),
        ProjectEvent::Reset { revision, reason } => reset(project, revision, reason),
        ProjectEvent::Hint(hint) => hint.live(),
    }
}
fn commit_event(project: &str, revision: u64, data: Value) -> LiveEvent {
    LiveEvent::Scoped(
        Event::default()
            .event("commit")
            .id(format!("{project}:{revision}"))
            .data(data.to_string()),
        project.into(),
    )
}
fn reset(project: &str, revision: u64, reason: &str) -> LiveEvent {
    LiveEvent::Scoped(
        Event::default().event("reset_required").data(
            json!({"projectId":project,"currentRevision":revision,"reason":reason}).to_string(),
        ),
        project.into(),
    )
}
