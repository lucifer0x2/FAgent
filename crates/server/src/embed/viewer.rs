//! Reads for a viewer in the same process: the functions behind the HTTP viewer routes, without
//! HTTP, SSE or a listener. Every read goes through the `AppState`'s `Storage`, so it shares the
//! one node memory with MCP.
use crate::{
    error::Result,
    events::{project_events, ProjectEvent, Start},
    export, schemas,
    workspace_events::{classify, Signal},
    ApiError, AppState,
};
use axum::body::Bytes;
use fagent_storage::{Finding, ProjectMeta, ReadView, ResidentMemory, SnapshotCacheIdentity};
use futures_util::{Stream, StreamExt};
use serde_json::json;
use std::{sync::Arc, time::Duration};
use tokio::{sync::broadcast::error::RecvError, time::Instant};

/// Bound on one [`LocalViewer::export`], the time the web viewer gives an export.
const EXPORT_WAIT: Duration = Duration::from_secs(60);

/// The answer to a project read that named the version it already holds.
#[derive(Clone)]
pub enum ViewRead {
    Unchanged,
    View {
        view: Arc<ReadView>,
        /// Names this version of the project; empty when the storage cannot tell versions apart.
        version: String,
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

/// The in-process viewer of one `AppState`. After a host replaces the `AppState`
/// ([`AppState::replacing`]), it builds a new `LocalViewer` and follows each project from the
/// last revision it has seen.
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

    /// The latest revision of `project` (ID or slug), unless it still is `version`. The view is
    /// the one node memory publishes: keeping it costs no second copy, and its nodes are shared
    /// with the revisions after it.
    pub async fn view(&self, project: &str, version: Option<&str>) -> Result<ViewRead> {
        let (project, held) = (project.to_owned(), version.map(str::to_owned));
        self.state
            .db(move |store| {
                if let Some(held) = held {
                    let current = store.snapshot_cache_identity(&project)?;
                    if current.is_some_and(|current| version_of(&current) == held) {
                        return Ok(ViewRead::Unchanged);
                    }
                }
                let (view, identity) = store.latest_view(&project)?;
                let version = identity.as_ref().map(version_of).unwrap_or_default();
                Ok(ViewRead::View { view, version })
            })
            .await
    }

    /// The projects node memory holds, by ID, with the bytes of each. Never blocks: it reads
    /// counters only, so a host may ask every second, on any thread. It touches no database and
    /// keeps no project in memory.
    pub fn resident_memory(&self) -> ResidentMemory {
        self.state.store.resident_memory()
    }

    /// Drops the project with this ID (not its slug) from node memory; whether it was there.
    /// It waits for no batch, and one in flight still commits. A caller that keeps a view of
    /// the project keeps that copy until it lets go; the next read or batch loads the project
    /// again. Without such a view this frees the project before it returns, tens of
    /// milliseconds for a large one: call it on a blocking worker, not on a UI thread.
    pub fn unload_project(&self, project_id: &str) -> bool {
        self.state.store.unload_project(project_id)
    }

    /// What the full validation of the project with this ID found, where the host has it run
    /// ([`fagent_storage::Storage::set_validate_on_load`]) and until the project moves on. Never
    /// blocks and touches no database.
    pub fn finding(&self, project_id: &str) -> Option<Finding> {
        self.state.store.finding(project_id)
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

    /// One node as a `png` (at 1x) or `svg` file, computed at `revision`, which must be the
    /// latest: the schema, checks and jobs of `POST /api/v1/projects/{project}/exports`.
    pub async fn export(
        &self,
        project: &str,
        node: &str,
        revision: u64,
        format: &str,
    ) -> Result<Bytes> {
        let request = json!({"projectId":project,"nodeIds":[node],"revision":revision,
            "settings":[{"format":format}],"waitMs":0});
        schemas::validate("export_nodes", &request)?;
        let mut answer = export::export_nodes(&self.state, request).await?;
        let mut job = answer["exports"][0].take();
        let id = job["jobId"].as_str().unwrap_or_default().to_owned();
        let deadline = Instant::now() + EXPORT_WAIT;
        while job["status"] == "pending" {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(ApiError::new("JOB_TIMEOUT", "The export takes too long"));
            }
            // A stopping runner fails its jobs, so this needs no signal of its own.
            job = (self.state.jobs)
                .wait(&id, left, std::future::pending())
                .await?;
        }
        if job["status"] != "ready" {
            let text = |key: &str| job["error"][key].as_str();
            return Err(ApiError::new(
                text("code").unwrap_or("EXPORT_FAILED"),
                text("message").unwrap_or("The export failed"),
            ));
        }
        Ok(self.state.jobs.file(&id, 0).await?.bytes)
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

/// Everything a snapshot can differ in: the revision, which project had it, and which assets
/// have their bytes.
fn version_of(identity: &SnapshotCacheIdentity) -> String {
    format!("{identity:?}")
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
