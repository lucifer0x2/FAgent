use crate::{
    error::{ApiError, Result},
    jobs::Jobs,
    selection::SelectionProvider,
    snapshot_http::SnapshotRepresentations,
    RenderBackend,
};
use fagent_storage::{ProjectHandle, ProjectMeta, Snapshot, Storage};
use rmcp::transport::streamable_http_server::session::{
    local::LocalSessionManager, SessionManager,
};
use serde_json::Value;
use std::{path::PathBuf, sync::Arc};
use tokio::sync::{broadcast, watch};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct Config {
    pub workspace: PathBuf,
    pub base_url: String,
    pub node: String,
    pub render_backend: RenderBackend,
    pub job_timeout: std::time::Duration,
    pub pipeline_identity: String,
    /// Lifetime and byte budget of export download files.
    pub export_files: crate::jobs::ExportRetention,
    /// Fraction of the viewport the Vello viewer draws beyond each edge (0 to 0.5; 0 is off),
    /// reported by `/api/v1/viewer` on both listeners.
    pub viewer_overscan: f64,
    /// `import_asset` `url` policy (Task 56): on by default, https and public addresses only.
    pub url_import: crate::url_fetch::UrlImport,
}
impl Config {
    /// The `chromium` backend, whatever the build's default is. A server names its backend with
    /// [`Self::for_backend`].
    pub fn new(workspace: PathBuf, port: u16) -> Self {
        Self::for_backend(workspace, port, RenderBackend::Chromium)
    }

    /// Select the backend before fingerprinting; native backends never probe the browser runtime.
    ///
    /// # Panics
    /// Native backends require the current executable to be readable for cache identity.
    pub fn for_backend(workspace: PathBuf, port: u16, render_backend: RenderBackend) -> Self {
        let pipeline_identity = match render_backend {
            RenderBackend::Chromium => crate::fingerprint::pipeline(&workspace),
            RenderBackend::Vello => crate::fingerprint::vello_pipeline(),
        };
        Self {
            workspace,
            base_url: format!("http://127.0.0.1:{port}"),
            node: "node".into(),
            render_backend,
            job_timeout: std::time::Duration::from_secs(45),
            pipeline_identity,
            export_files: Default::default(),
            viewer_overscan: 0.0,
            url_import: Default::default(),
        }
    }
}
#[derive(Clone)]
pub struct AppState {
    pub store: Storage,
    pub config: Arc<Config>,
    pub events: broadcast::Sender<Value>,
    pub jobs: Arc<Jobs>,
    pub(crate) snapshot_representations: SnapshotRepresentations,
    pub(crate) viewer_auth_limits: Arc<crate::viewer_auth::limits::Limits>,
    pub(crate) url_fetcher: Arc<crate::url_fetch::Fetcher>,
    shutdown: Arc<watch::Sender<bool>>,
    /// Ends every MCP Streamable HTTP stream, which do not watch `shutdown`: idle session GET
    /// streams and also tool-call responses still being written. Only `ServerHandle::stop`
    /// cancels it, after open requests had their grace period (`cancel_mcp`).
    mcp_cancel: CancellationToken,
    /// The sessions of the MCP service of `http::router`. Each one runs as its own task with a
    /// clone of this state and ends by itself only after its idle timeout
    /// (`close_mcp_sessions`).
    pub(crate) mcp_sessions: Arc<LocalSessionManager>,
    /// What is selected in the window of the host, if it has one.
    pub(crate) selection: Option<SelectionProvider>,
}
impl AppState {
    pub fn new(store: impl Into<Storage>, config: Config) -> Self {
        Self::over(store.into(), config, broadcast::channel(128).0)
    }
    /// The state that follows `old` over the same storage, for a host that changes the `Config`
    /// or the listener. A tool call that outlives the stop of `old` still commits
    /// (`ServerHandle::stop`): both send their events to one channel, so whoever follows a
    /// project here learns of that commit too. Stop `old` first; its streams end with it.
    pub fn replacing(old: &Self, config: Config) -> Self {
        Self {
            selection: old.selection.clone(),
            ..Self::over(old.store.clone(), config, old.events.clone())
        }
    }
    /// Adds the tool `get_selection`, which answers with what `provider` says.
    pub fn with_selection(self, provider: SelectionProvider) -> Self {
        Self {
            selection: Some(provider),
            ..self
        }
    }
    fn over(store: Storage, config: Config, events: broadcast::Sender<Value>) -> Self {
        let config = Arc::new(config);
        let jobs = Jobs::start(config.clone(), events.clone(), store.clone());
        let url_fetcher = Arc::new(crate::url_fetch::Fetcher::new(config.url_import.clone()));
        let (shutdown, stop) = watch::channel(false);
        crate::memory_sweep::spawn(&store, stop);
        Self {
            store,
            config,
            events,
            jobs,
            snapshot_representations: SnapshotRepresentations::new(),
            viewer_auth_limits: Arc::new(crate::viewer_auth::limits::Limits::new()),
            url_fetcher,
            shutdown: Arc::new(shutdown),
            mcp_cancel: CancellationToken::new(),
            mcp_sessions: Arc::default(),
            selection: None,
        }
    }
    /// Tells long-lived streams, and the timer of node memory, to finish. Without it an open event stream holds a graceful
    /// shutdown open for as long as its client stays connected. `send_replace` sets the flag even
    /// while no stream is subscribed, so a stream opened later still sees it. MCP streams are
    /// not affected, so an MCP tool call in flight still gets its answer.
    pub fn begin_shutdown(&self) {
        self.shutdown.send_replace(true);
    }
    /// The token the MCP service of `http::router` ends its streams on.
    pub(crate) fn mcp_token(&self) -> CancellationToken {
        self.mcp_cancel.child_token()
    }
    /// Ends every MCP stream now, cutting a tool-call answer still in flight.
    pub(crate) fn cancel_mcp(&self) {
        self.mcp_cancel.cancel();
    }
    /// Ends every MCP session, so none keeps a clone of this state (and with it the storage,
    /// whose SQLite lock a host may need released) until its idle timeout.
    pub(crate) async fn close_mcp_sessions(&self) {
        let ids: Vec<_> = self
            .mcp_sessions
            .sessions
            .read()
            .await
            .keys()
            .cloned()
            .collect();
        for id in ids {
            // An error means that the session has already ended.
            let _ = self.mcp_sessions.close_session(&id).await;
        }
    }
    /// Stops this state's render runner before a host replaces the `AppState`: new renders fail
    /// with `RENDER_STOPPED`, queued ones fail with it too, and the running one finishes or
    /// fails at its own deadline. Returns true when the runner exited within `grace`.
    pub async fn stop_jobs(&self, grace: std::time::Duration) -> bool {
        self.jobs.stop(grace).await
    }
    /// Resolves once `begin_shutdown` has been called, immediately if it already was.
    pub async fn shutting_down(&self) {
        let mut receiver = self.shutdown.subscribe();
        let _ = receiver.wait_for(|stop| *stop).await;
    }
    pub async fn db<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(Storage) -> fagent_storage::Result<T> + Send + 'static,
    {
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || f(store))
            .await
            .map_err(|_| ApiError::new("INTERNAL_ERROR", "Storage task failed"))?
            .map_err(Into::into)
    }
    pub async fn snapshot(&self, id: String) -> Result<Snapshot> {
        self.db(move |s| s.snapshot(&id)).await
    }
    /// Canonical ID, slug and current revision by ID or slug, without loading the design.
    /// Fails with the same codes as `snapshot` (for example `PROJECT_NOT_FOUND`).
    pub async fn project_meta(&self, id: String) -> Result<ProjectMeta> {
        self.db(move |s| s.project_meta(&id)).await
    }
    /// The project's current revision, or `fallback` when it cannot be read.
    pub async fn revision_or(&self, id: String, fallback: u64) -> u64 {
        self.project_meta(id)
            .await
            .map_or(fallback, |meta| meta.revision)
    }
    /// Runs `f` on the backend's project named by id or slug, off the async reactor.
    pub async fn project<T, F>(&self, id: String, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&ProjectHandle) -> fagent_storage::Result<T> + Send + 'static,
    {
        self.db(move |s| {
            let project = s.open_project(&id)?;
            f(&project)
        })
        .await
    }
}
