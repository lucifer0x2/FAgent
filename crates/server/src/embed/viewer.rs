//! Reads for a viewer in the same process: the functions behind the HTTP viewer routes, without
//! HTTP, SSE or a listener. Every read goes through the `AppState`'s `Storage`, so it shares the
//! one node memory with MCP.
use crate::{
    error::Result,
    events::{project_events, ProjectEvent, Start},
    snapshot_http,
    workspace_events::{classify, Signal},
    ApiError, AppState,
};
use axum::body::Bytes;
use fagent_storage::ProjectMeta;
use futures_util::{Stream, StreamExt};
use tokio::sync::broadcast::error::RecvError;

/// The answer to a snapshot read that named an `ETag` it already holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotRead {
    Unchanged,
    /// The JSON body and strong `ETag` that `GET /api/v1/projects/{project}/snapshot` answers.
    Snapshot {
        json: Bytes,
        etag: String,
    },
}

/// One change of a followed project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectChange {
    /// Commits arrive in revision order without gaps.
    Commit { revision: u64 },
    /// The change log cannot continue from the follower's revision; reload the snapshot at
    /// `revision` and follow again. The stream ends after this.
    Reset { revision: u64 },
}

/// The in-process viewer of one `AppState`. After a host replaces the `AppState`, it builds a
/// new `LocalViewer` and follows each project from the last revision it has seen.
#[derive(Clone)]
pub struct LocalViewer {
    state: AppState,
}

impl LocalViewer {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }

    /// Every project, in slug order.
    pub async fn projects(&self) -> Result<Vec<ProjectMeta>> {
        self.state.db(|store| store.list_projects()).await
    }

    /// The latest snapshot of `project` (ID or slug), unless it still has `etag`.
    pub async fn snapshot(&self, project: &str, etag: Option<&str>) -> Result<SnapshotRead> {
        let (json, current) = snapshot_http::local(&self.state, project.to_owned()).await?;
        Ok(if etag == Some(current.as_str()) {
            SnapshotRead::Unchanged
        } else {
            SnapshotRead::Snapshot {
                json,
                etag: current,
            }
        })
    }

    /// The exact bytes of a registered font (project or bundled).
    pub async fn font(&self, project: &str, font: &str) -> Result<Vec<u8>> {
        let font = font.to_owned();
        let (_, _, bytes) = self
            .state
            .project(project.to_owned(), move |p| p.read_font(&font))
            .await?;
        Ok(bytes)
    }

    /// The verified bytes of an asset and its media type.
    pub async fn asset(&self, project: &str, asset: &str) -> Result<(String, Vec<u8>)> {
        let asset = asset.to_owned();
        let (meta, bytes) = self
            .state
            .project(project.to_owned(), move |p| p.read_asset(&asset))
            .await?;
        Ok((meta.media_type, bytes))
    }

    /// Changes of `project` (ID or slug) after `revision`: committed ones first, from the
    /// durable log, then live. Ends after a `Reset` and when the `AppState` shuts down.
    pub async fn follow(
        &self,
        project: &str,
        revision: u64,
    ) -> Result<impl Stream<Item = ProjectChange> + Send + 'static> {
        // Subscribed before the metadata read, so no commit falls between them.
        let receiver = self.state.events.subscribe();
        let meta = self.state.project_meta(project.to_owned()).await?;
        let start = if revision > meta.revision {
            Start::Reset(meta.revision)
        } else {
            Start::After(revision)
        };
        Ok(
            project_events(self.state.clone(), receiver, meta.project_id, start).filter_map(
                |event| async move {
                    match event {
                        ProjectEvent::Commit { revision, .. } => {
                            Some(ProjectChange::Commit { revision })
                        }
                        ProjectEvent::Reset { revision, .. } => {
                            Some(ProjectChange::Reset { revision })
                        }
                        ProjectEvent::Hint(_) => None,
                    }
                },
            ),
        )
    }

    /// One item whenever the project list may have changed (a project was created, committed
    /// to or changed visibility, or messages were missed). Ends when the `AppState` shuts down.
    pub fn workspace(&self) -> impl Stream<Item = ()> + Send + 'static {
        let state = self.state.clone();
        let mut receiver = state.events.subscribe();
        async_stream::stream! {
            loop {
                let next = tokio::select! {
                    biased;
                    _ = state.shutting_down() => return,
                    message = receiver.recv() => message,
                };
                match next {
                    Ok(message) => {
                        if let Signal::Forward(_) = classify(&message, None) {
                            yield ();
                        }
                    }
                    Err(RecvError::Lagged(_)) => yield (),
                    Err(RecvError::Closed) => return,
                }
            }
        }
    }
}

impl ApiError {
    /// The stable error code, for example `PROJECT_NOT_FOUND`.
    pub fn code(&self) -> &str {
        &self.0.code
    }

    /// The client-safe message.
    pub fn message(&self) -> &str {
        &self.0.message
    }
}
