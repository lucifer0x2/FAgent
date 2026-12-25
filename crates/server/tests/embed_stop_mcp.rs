//! `ServerHandle::stop` with MCP clients connected: a tool call in flight still gets its answer
//! within the grace period, and an idle MCP session stream is ended after it, so the stop still
//! drains instead of leaving a connection (and its `AppState`) behind.
use fagent_server::{
    embed::{ServerHandle, Stopped, SHUTDOWN_GRACE},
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

/// SQLite storage whose first `list_projects` reports that it started and then waits for the
/// test to release it: a tool call the test holds in flight.
struct Gated {
    inner: SqliteBackend,
    armed: AtomicBool,
    entered: Mutex<mpsc::Sender<()>>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl StorageBackend for Gated {
    fn list_projects(&self) -> Result<Vec<ProjectMeta>> {
        if self.armed.swap(false, Ordering::SeqCst) {
            let _ = self.entered.lock().unwrap().send(());
            let _ = self
                .release
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(10));
        }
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

#[tokio::test]
async fn a_tool_call_in_flight_at_stop_still_gets_its_answer() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path().join("data")).unwrap();
    store.create_project("kept", "Kept").unwrap();
    let (entered, entered_rx) = mpsc::channel();
    let (release, release_rx) = mpsc::channel();
    let storage = Storage::new(Gated {
        inner: SqliteBackend::new(store),
        armed: AtomicBool::new(true),
        entered: Mutex::new(entered),
        release: Mutex::new(release_rx),
    });
    let handle = serve(storage).await;
    let (client, url, session) = session(&handle).await;
    let call = tokio::spawn(async move {
        client
            .post(&url)
            .header("accept", "application/json, text/event-stream")
            .header("mcp-session-id", session)
            .json(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
                "params":{"name":"list_projects","arguments":{}}}))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
    });
    tokio::task::spawn_blocking(move || entered_rx.recv_timeout(Duration::from_secs(10)))
        .await
        .unwrap()
        .expect("the tool call never reached storage");
    let started = Instant::now();
    let stop = tokio::spawn(handle.stop());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!stop.is_finished(), "stop must wait for the tool call");
    release.send(()).unwrap();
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
