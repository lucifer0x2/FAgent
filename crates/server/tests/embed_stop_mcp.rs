//! `ServerHandle::stop` with MCP clients connected: a tool call in flight still gets its answer
//! within the grace period, and an idle MCP session stream is ended after it, so the stop still
//! drains instead of leaving a connection (and its `AppState`) behind. A tool call that takes
//! longer loses its answer but not its commit, which the next `AppState` tells its followers.
use fagent_server::{
    embed::{LocalViewer, ProjectChange, ServerHandle, Stopped, SHUTDOWN_GRACE},
    AppState, Config, RenderBackend,
};
use fagent_storage::{
    Asset, BatchFileRequest, BatchRequest, BatchResult, Commit, DryRunResult, Font,
    ImportAssetRequest, ImportAssetResult, ImportAssetsRequest, ImportAssetsResult, ProjectMeta,
    Result, Snapshot, SqliteBackend, Storage, StorageBackend, Store,
};
use futures_util::StreamExt;
use reqwest::{header::HeaderValue, Client};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Mutex,
    },
    time::{Duration, Instant},
};

/// SQLite storage whose first `list_projects` or `apply_batch` reports that it started and then
/// waits for the test to release it: a tool call the test holds in flight.
struct Gated {
    inner: SqliteBackend,
    armed: AtomicBool,
    entered: Mutex<mpsc::Sender<()>>,
    release: Mutex<mpsc::Receiver<()>>,
}

/// The test's side of a [`Gated`] storage.
struct Gate {
    entered: mpsc::Receiver<()>,
    release: mpsc::Sender<()>,
}

impl Gated {
    fn over(store: Store) -> (Storage, Gate) {
        let (entered, entered_rx) = mpsc::channel();
        let (release, release_rx) = mpsc::channel();
        let gated = Self {
            inner: SqliteBackend::new(store),
            armed: AtomicBool::new(true),
            entered: Mutex::new(entered),
            release: Mutex::new(release_rx),
        };
        let entered = entered_rx;
        (Storage::new(gated), Gate { entered, release })
    }

    fn wait(&self) {
        if self.armed.swap(false, Ordering::SeqCst) {
            let _ = self.entered.lock().unwrap().send(());
            let release = self.release.lock().unwrap();
            let _ = release.recv_timeout(Duration::from_secs(20));
        }
    }
}

impl StorageBackend for Gated {
    fn list_projects(&self) -> Result<Vec<ProjectMeta>> {
        self.wait();
        self.inner.list_projects()
    }
    fn create_project(&self, slug: &str, name: &str) -> Result<ProjectMeta> {
        self.inner.create_project(slug, name)
    }
    fn project_meta(&self, key: &str) -> Result<ProjectMeta> {
        self.inner.project_meta(key)
    }
    fn snapshot(&self, project: &str) -> Result<Snapshot> {
        self.inner.snapshot(project)
    }
    fn apply_batch(&self, project: &str, request: BatchRequest) -> Result<BatchResult> {
        self.wait();
        self.inner.apply_batch(project, request)
    }
    fn dry_run_batch(&self, project: &str, request: BatchRequest) -> Result<DryRunResult> {
        self.inner.dry_run_batch(project, request)
    }
    fn commits_after(&self, project: &str, revision: u64, limit: usize) -> Result<Vec<Commit>> {
        self.inner.commits_after(project, revision, limit)
    }
    fn import_asset(
        &self,
        project: &str,
        request: ImportAssetRequest,
    ) -> Result<ImportAssetResult> {
        self.inner.import_asset(project, request)
    }
    fn import_assets(
        &self,
        project: &str,
        request: ImportAssetsRequest,
    ) -> Result<ImportAssetsResult> {
        self.inner.import_assets(project, request)
    }
    fn read_asset(&self, project: &str, id: &str) -> Result<(Asset, Vec<u8>)> {
        self.inner.read_asset(project, id)
    }
    fn read_font(&self, project: &str, id: &str) -> Result<(Font, String, Vec<u8>)> {
        self.inner.read_font(project, id)
    }
    fn read_batch_file_operations(
        &self,
        project: &str,
        request: &BatchFileRequest,
    ) -> Result<Value> {
        self.inner.read_batch_file_operations(project, request)
    }
}

async fn serve(storage: Storage) -> ServerHandle {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let config = Config::for_backend(workspace, port, RenderBackend::Vello);
    ServerHandle::serve(listener, AppState::new(storage, config))
}

/// An initialized MCP session: the client, the endpoint and the session ID.
async fn session(handle: &ServerHandle) -> (Client, String, HeaderValue) {
    let client = Client::new();
    let url = format!("http://{}/mcp", handle.local_addr());
    let initialized = client
        .post(&url)
        .header("accept", "application/json, text/event-stream")
        .json(
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","capabilities":{},
            "clientInfo":{"name":"embed-stop","version":"1"}}}),
        )
        .send()
        .await
        .unwrap();
    assert!(initialized.status().is_success());
    let session = initialized.headers()["mcp-session-id"].clone();
    let _ = initialized.bytes().await.unwrap();
    let notified = client
        .post(&url)
        .header("accept", "application/json, text/event-stream")
        .header("mcp-session-id", session.clone())
        .json(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .send()
        .await
        .unwrap();
    assert!(notified.status().is_success());
    (client, url, session)
}

/// A tool call that storage holds back: what its client gets in the end.
async fn held(
    handle: &ServerHandle,
    entered: mpsc::Receiver<()>,
    tool: &'static str,
    arguments: Value,
) -> tokio::task::JoinHandle<String> {
    let (client, url, session) = session(handle).await;
    let call = tokio::spawn(async move {
        let request = client
            .post(&url)
            .header("accept", "application/json, text/event-stream")
            .header("mcp-session-id", session)
            .json(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
                "params":{"name":tool,"arguments":arguments}}));
        let response = request.send().await.unwrap();
        response.text().await.unwrap_or_default()
    });
    tokio::task::spawn_blocking(move || entered.recv_timeout(Duration::from_secs(10)))
        .await
        .unwrap()
        .expect("the tool call never reached storage");
    call
}

/// A tool call that outlives the stop is cut off, yet it commits. Whoever follows the project
/// on the state that came after is told, as nothing else would tell them.
#[tokio::test]
async fn a_commit_that_outlives_the_stop_reaches_the_followers_of_the_next_state() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path().join("data")).unwrap();
    let project = store.create_project("kept", "Kept").unwrap();
    let id = project.id().to_owned();
    drop(project);
    let (storage, gate) = Gated::over(store);
    let config = Config::for_backend(root.path().into(), 0, RenderBackend::Vello);
    let old = AppState::new(storage, config.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let handle = ServerHandle::serve(listener, old.clone());
    let page = json!({"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}});
    let batch = json!({"projectId":id,"idempotencyKey":"late","operations":[page]});
    let call = held(&handle, gate.entered, "apply_batch", batch).await;
    assert_eq!(handle.stop().await.unwrap(), Stopped::Drained);
    assert!(!call.await.unwrap().contains("\"id\":2"), "cut off");

    let next = AppState::replacing(&old, config);
    drop(old);
    let changes = LocalViewer::new(next).follow(&id, 0).await.unwrap();
    let mut changes = std::pin::pin!(changes);
    let early = tokio::time::timeout(Duration::from_millis(300), changes.next()).await;
    assert!(early.is_err(), "nothing is committed yet");
    gate.release.send(()).unwrap();
    let change = tokio::time::timeout(Duration::from_secs(10), changes.next()).await;
    let change = change.expect("the late commit is told");
    assert_eq!(change, Some(ProjectChange::Commit { revision: 1 }));
}

#[tokio::test]
async fn a_tool_call_in_flight_at_stop_still_gets_its_answer() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path().join("data")).unwrap();
    store.create_project("kept", "Kept").unwrap();
    let (storage, gate) = Gated::over(store);
    let handle = serve(storage).await;
    let call = held(&handle, gate.entered, "list_projects", json!({})).await;
    let started = Instant::now();
    let stop = tokio::spawn(handle.stop());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!stop.is_finished(), "stop must wait for the tool call");
    gate.release.send(()).unwrap();
    let answer = call.await.unwrap();
    let message: Value = answer
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .filter_map(|data| serde_json::from_str(data.trim()).ok())
        .find(|message: &Value| message["id"] == 2)
        .unwrap_or_else(|| panic!("no answer to the tool call: {answer:?}"));
    assert!(message.get("error").is_none(), "{message}");
    assert!(message["result"].to_string().contains("kept"), "{message}");
    assert_eq!(stop.await.unwrap().unwrap(), Stopped::Drained);
    assert!(
        started.elapsed() < SHUTDOWN_GRACE,
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn a_stopped_listener_leaves_no_mcp_session_holding_the_storage() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let handle = serve(Store::open(&data).unwrap().into()).await;
    let (_client, _, _) = session(&handle).await;
    assert_eq!(handle.stop().await.unwrap(), Stopped::Drained);
    // The session never ended by itself (it is idle for minutes first), yet the last clone of
    // the state goes away and releases the lock on the data root.
    let released = tokio::time::timeout(Duration::from_secs(2), async {
        while Store::open(&data).is_err() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(released.is_ok(), "an MCP session still holds the data root");
}

#[tokio::test]
async fn an_idle_mcp_session_stream_is_ended_after_the_grace_period_and_drains() {
    let root = tempfile::tempdir().unwrap();
    let handle = serve(Store::open(root.path().join("data")).unwrap().into()).await;
    let (client, url, session) = session(&handle).await;
    let stream = client
        .get(&url)
        .header("accept", "text/event-stream")
        .header("mcp-session-id", session)
        .send()
        .await
        .unwrap();
    assert!(stream.status().is_success(), "{}", stream.status());
    let mut stream = stream.bytes_stream();
    let started = Instant::now();
    assert_eq!(handle.stop().await.unwrap(), Stopped::Drained);
    let elapsed = started.elapsed();
    // The stream holds the connection open for the whole grace period, then is ended.
    assert!(elapsed >= SHUTDOWN_GRACE, "{elapsed:?}");
    assert!(
        elapsed < SHUTDOWN_GRACE + Duration::from_secs(1),
        "{elapsed:?}"
    );
    let ended = tokio::time::timeout(Duration::from_secs(1), async {
        while let Some(Ok(_)) = stream.next().await {}
    })
    .await;
    assert!(ended.is_ok(), "the MCP stream must end with the listener");
}
