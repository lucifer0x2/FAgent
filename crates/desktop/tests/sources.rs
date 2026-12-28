//! `LocalSource` and `RemoteSource` answer the same for the same project; the remote one also
//! against a password-protected public viewer without live updates.
#[allow(dead_code)]
mod support;

use axum::{
    body::Body,
    extract::{Request, State},
    response::Response,
    Router,
};
use fagent_desktop::{
    board::Document,
    source::{Change, Design, RemoteSource, SnapshotRead, Source},
};
use fagent_server::{embed::ServerHandle, AppState, Config, PublicViewer, RenderBackend};
use fagent_storage::Store;
use serde_json::json;
use support::{next, started, Mcp};

const PASSWORD: &str = "a desktop test passphrase";

#[tokio::test(flavor = "multi_thread")]
async fn both_sources_answer_the_same_reads_and_changes() {
    let root = tempfile::tempdir().unwrap();
    let service = started(root.path(), Some(0)).await;
    let mcp = Mcp::connect(&service).await;
    let project = mcp.project("shared").await;
    let local = service.source().unwrap();
    let origin = service.status().listener.unwrap();
    let (remote, info) = RemoteSource::connect(&origin, None).await.unwrap();
    assert!(!info.read_only && info.live_updates && !info.password_required);
    assert!(info.version.is_some());

    let projects = local.projects().await.unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].slug, "shared");
    assert_eq!(remote.projects().await.unwrap(), projects);

    let mut answers = Vec::new();
    for source in [&local as &dyn AsSource, &remote] {
        let source = source.as_source();
        let first = source.snapshot(&project, None).await.unwrap();
        let SnapshotRead::Snapshot { design, etag } = first else {
            panic!("a first read has a body");
        };
        let is_shared = matches!(design, Design::Shared(_));
        let document = Document::read(design).unwrap();
        assert_eq!(document.revision, projects[0].revision);
        answers.push((is_shared, document.view().to_snapshot()));
        let again = source.snapshot(&project, Some(&etag)).await.unwrap();
        assert!(matches!(again, SnapshotRead::Unchanged));
        let missing = source.snapshot("p_missing", None).await.unwrap_err();
        assert_eq!(missing.code, "PROJECT_NOT_FOUND");
    }
    // The same project, but only this process's own is the copy that node memory holds.
    assert_eq!(answers[0].1, answers[1].1);
    assert!(answers[0].0 && !answers[1].0);
    let font = local.font(&project, "font_bundled").await.unwrap();
    assert!(font.len() > 1000);
    assert_eq!(remote.font(&project, "font_bundled").await.unwrap(), font);

    // Both replay the durable log from the start, then see a new commit live.
    let first = projects[0].revision;
    let mut in_process = local.follow(&project, first - 1);
    let mut over_http = remote.follow(&project, first - 1);
    assert_eq!(next(&mut in_process).await, Change::Revision(first));
    assert_eq!(next(&mut over_http).await, Change::Connected);
    assert_eq!(next(&mut over_http).await, Change::Revision(first));
    let edited = mcp.edit(&project, "#ff0000").await;
    assert_eq!(edited, first + 1);
    assert_eq!(next(&mut in_process).await, Change::Revision(edited));
    assert_eq!(next(&mut over_http).await, Change::Revision(edited));

    // A new project reaches both project lists as a hint.
    let mut hint = local.workspace();
    let mut remote_hint = remote.workspace();
    next(&mut remote_hint).await; // the list is read again on every open
    mcp.call("create_project", json!({"slug":"later","name":"Later"}))
        .await;
    next(&mut hint).await;
    next(&mut remote_hint).await;
    assert_eq!(remote.projects().await.unwrap().len(), 2);
}

/// The two source types behind one loop.
trait AsSource {
    fn as_source(&self) -> &dyn Source;
}
impl AsSource for std::sync::Arc<dyn Source> {
    fn as_source(&self) -> &dyn Source {
        &**self
    }
}
impl AsSource for RemoteSource {
    fn as_source(&self) -> &dyn Source {
        self
    }
}

const PUBLIC: &str = "https://canvas.example.ts.net";

/// The HTTPS front of a public viewer: forwards to the listener with the configured origin.
async fn front(State(target): State<String>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let path = parts.uri.path_and_query().unwrap().as_str();
    let mut headers = parts.headers;
    headers.insert("host", "canvas.example.ts.net".parse().unwrap());
    if headers.contains_key("origin") {
        headers.insert("origin", PUBLIC.parse().unwrap());
    }
    let body = axum::body::to_bytes(body, 1 << 20).await.unwrap();
    let answer = reqwest::Client::new()
        .request(parts.method, format!("{target}{path}"))
        .headers(headers)
        .body(body)
        .send()
        .await
        .unwrap();
    let mut response = Response::builder().status(answer.status());
    *response.headers_mut().unwrap() = answer.headers().clone();
    response
        .body(Body::from_stream(answer.bytes_stream()))
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_public_viewer_needs_its_password_and_reports_no_live_updates() {
    let root = tempfile::tempdir().unwrap();
    // One storage, first behind a local listener (to author and set the password) and then
    // behind the public one.
    let storage: fagent_storage::Storage = Store::open(root.path()).unwrap().into();
    let bind = || tokio::net::TcpListener::bind("127.0.0.1:0");
    let author = bind().await.unwrap();
    let config = Config::for_backend(
        "no-workspace".into(),
        author.local_addr().unwrap().port(),
        RenderBackend::Vello,
    );
    let state = AppState::new(storage, config);
    let local = ServerHandle::serve(author, state.clone());
    let mcp = Mcp::at(&format!("http://{}/mcp", local.local_addr())).await;
    let public = mcp.project("public").await;
    let private = mcp.project("private").await;
    mcp.call(
        "update_project",
        json!({"projectId":public,"privacy_status":"public"}),
    )
    .await;
    mcp.call("set_public_viewer_password", json!({"password":PASSWORD}))
        .await;
    let listener = bind().await.unwrap();
    let target = format!("http://{}", listener.local_addr().unwrap());
    let _viewer = ServerHandle::serve_public(listener, PublicViewer::new(PUBLIC).unwrap(), state);
    let proxy = bind().await.unwrap();
    let origin = format!("http://{}", proxy.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(proxy, Router::new().fallback(front).with_state(target))
            .await
            .unwrap();
    });

    for wrong in [None, Some("wrong-passphrase".to_owned())] {
        let error = RemoteSource::connect(&origin, wrong).await.err().unwrap();
        assert_eq!(error.code, "VIEWER_AUTH_REQUIRED");
        assert!(!error.to_string().contains("wrong-passphrase"), "{error}");
    }
    let (source, info) = RemoteSource::connect(&origin, Some(PASSWORD.into()))
        .await
        .unwrap();
    assert!(info.read_only && !info.live_updates && info.password_required);
    let projects = source.projects().await.unwrap();
    assert_eq!(projects.len(), 1, "private projects are not listed");
    assert_eq!(projects[0].project_id, public);
    assert!(matches!(
        source.snapshot(&public, None).await.unwrap(),
        SnapshotRead::Snapshot { .. }
    ));
    let hidden = source.snapshot(&private, None).await.unwrap_err();
    assert_eq!(hidden.code, "PROJECT_NOT_FOUND");
    let mut changes = source.follow(&public, projects[0].revision);
    assert_eq!(next(&mut changes).await, Change::LiveDisabled);
    use futures_util::StreamExt;
    assert_eq!(changes.next().await, None, "no retry on a refusal");
}

#[tokio::test]
async fn a_process_that_is_not_fagent_is_refused() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let app = Router::new().fallback(|| async { "hello" });
        axum::serve(listener, app).await.unwrap();
    });
    let error = RemoteSource::connect(&origin, None).await.err().unwrap();
    assert_eq!(error.code, "INVALID_RESPONSE");
    let gone = format!("http://127.0.0.1:{}", support::free_port());
    let error = RemoteSource::connect(&gone, None).await.err().unwrap();
    assert_eq!(error.code, "SERVER_UNREACHABLE");
}
