//! The embedding API's listener and port probe: `ServerHandle` drains open event and MCP
//! streams within the grace period and closes the port; `port_probe` tells a free port from one
//! held by FAgent, by an older FAgent or by another process.
use fagent_server::{
    embed::{port_probe, FagentInfo, PortStatus, ServerHandle, Stopped, SHUTDOWN_GRACE},
    AppState, Config, RenderBackend,
};
use fagent_storage::{Storage, Store};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener},
    path::PathBuf,
    time::{Duration, Instant},
};

fn state(storage: Storage, port: u16) -> AppState {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    AppState::new(
        storage,
        Config::for_backend(workspace, port, RenderBackend::Vello),
    )
}

/// A handle on an available loopback port whose `Config` names that port, as a host builds it.
async fn serve(storage: Storage) -> (ServerHandle, AppState) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let state = state(storage, port);
    (ServerHandle::serve(listener, state.clone()), state)
}

fn storage(root: &tempfile::TempDir) -> Storage {
    Store::open(root.path().join("data")).unwrap().into()
}

async fn viewer(address: SocketAddr) -> Value {
    reqwest::get(format!("http://{address}/api/v1/viewer"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

#[tokio::test]
async fn stop_drains_open_event_streams_within_the_grace_period_and_closes_the_port() {
    let root = tempfile::tempdir().unwrap();
    let (handle, _) = serve(storage(&root)).await;
    let address = handle.local_addr();
    let capabilities = viewer(address).await;
    assert_eq!(capabilities["server"]["name"], "FAgent", "{capabilities}");
    assert_eq!(
        capabilities["server"]["version"],
        env!("CARGO_PKG_VERSION"),
        "{capabilities}"
    );
    let response = reqwest::get(format!("http://{address}/api/v1/events"))
        .await
        .unwrap();
    assert!(response.status().is_success());
    let mut stream = response.bytes_stream();
    let started = Instant::now();
    assert_eq!(handle.stop().await.unwrap(), Stopped::Drained);
    assert!(
        started.elapsed() < SHUTDOWN_GRACE,
        "{:?}",
        started.elapsed()
    );
    let ended = tokio::time::timeout(Duration::from_secs(1), async {
        while let Some(Ok(_)) = stream.next().await {}
    })
    .await;
    assert!(ended.is_ok(), "the event stream must end with the listener");
    assert!(tokio::net::TcpStream::connect(address).await.is_err());
}

/// Opens an MCP session and its standalone GET event stream, which stays open between
/// server messages (keep-alive every 15 s).
async fn mcp_stream(address: SocketAddr) -> reqwest::Response {
    let client = reqwest::Client::new();
    let url = format!("http://{address}/mcp");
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
    let stream = client
        .get(&url)
        .header("accept", "text/event-stream")
        .header("mcp-session-id", session)
        .send()
        .await
        .unwrap();
    assert!(stream.status().is_success(), "{}", stream.status());
    stream
}

#[tokio::test]
async fn stop_ends_an_open_mcp_stream_and_drains() {
    let root = tempfile::tempdir().unwrap();
    let (handle, _) = serve(storage(&root)).await;
    let mut stream = mcp_stream(handle.local_addr()).await.bytes_stream();
    let started = Instant::now();
    assert_eq!(handle.stop().await.unwrap(), Stopped::Drained);
    assert!(
        started.elapsed() < SHUTDOWN_GRACE,
        "{:?}",
        started.elapsed()
    );
    let ended = tokio::time::timeout(Duration::from_secs(1), async {
        while let Some(Ok(_)) = stream.next().await {}
    })
    .await;
    assert!(ended.is_ok(), "the MCP stream must end with the listener");
}

#[tokio::test]
async fn a_new_app_state_over_the_same_storage_serves_on_another_port() {
    let root = tempfile::tempdir().unwrap();
    let storage = storage(&root);
    storage.create_project("kept", "Kept").unwrap();
    let (first, old_state) = serve(storage.clone()).await;
    assert_eq!(first.stop().await.unwrap(), Stopped::Drained);
    assert!(old_state.stop_jobs(SHUTDOWN_GRACE).await);
    // `start` binds the requested address itself; port 0 picks an available one.
    let second = ServerHandle::start(
        state(storage.clone(), 0),
        SocketAddr::from(([127, 0, 0, 1], 0)),
    )
    .await
    .unwrap();
    let address = second.local_addr();
    assert_ne!(address.port(), 0);
    let projects: Value = reqwest::get(format!("http://{address}/api/v1/projects"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(projects.to_string().contains("\"kept\""), "{projects}");
    assert_eq!(second.stop().await.unwrap(), Stopped::Drained);
}

#[tokio::test]
async fn port_probe_reports_free_and_a_fagent_listener_with_its_version() {
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    assert_eq!(port_probe(port).await, PortStatus::Free);
    // The probe released its bind: the port can be taken again.
    drop(TcpListener::bind(("127.0.0.1", port)).unwrap());

    let root = tempfile::tempdir().unwrap();
    let (handle, _) = serve(storage(&root)).await;
    assert_eq!(
        port_probe(handle.local_addr().port()).await,
        PortStatus::InUse {
            fagent: Some(FagentInfo {
                version: Some(env!("CARGO_PKG_VERSION").into())
            })
        }
    );
    handle.stop().await.unwrap();
}

/// Answers each connection once with `body` as a `200` JSON response and keeps the connection
/// open, as a keep-alive server may: the probe reads the body by its length.
fn fake_http(body: &'static str) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let mut open = Vec::new();
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut request = [0; 1024];
            let _ = stream.read(&mut request);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            open.push(stream);
        }
    });
    port
}

#[tokio::test]
async fn port_probe_recognizes_an_older_fagent_and_other_processes() {
    let older = fake_http(r#"{"readOnly":false,"liveUpdates":true,"overscan":0.0}"#);
    assert_eq!(
        port_probe(older).await,
        PortStatus::InUse {
            fagent: Some(FagentInfo { version: None })
        }
    );
    let other = fake_http(r#"{"status":"ok"}"#);
    assert_eq!(port_probe(other).await, PortStatus::InUse { fagent: None });
    // A listener that never answers is in use by an unknown process, within the probe bound.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let started = Instant::now();
    assert_eq!(
        port_probe(silent.local_addr().unwrap().port()).await,
        PortStatus::InUse { fagent: None }
    );
    assert!(started.elapsed() < Duration::from_secs(3));
}
