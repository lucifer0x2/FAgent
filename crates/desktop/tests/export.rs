//! Both sources export the same node to the same file, and fail with the server's own errors.
#[allow(dead_code)]
mod support;

use fagent_desktop::source::{Export, ExportFormat, RemoteSource, Source};
use serde_json::json;
use support::{started, Mcp};

fn export(project: &str, node: &str, revision: u64, format: ExportFormat) -> Export {
    Export {
        project: project.into(),
        node: node.into(),
        revision,
        format,
        file_name: String::new(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn both_sources_export_the_same_files_and_errors() {
    let root = tempfile::tempdir().unwrap();
    let service = started(root.path(), Some(0)).await;
    let mcp = Mcp::connect(&service).await;
    let project = mcp.project("shared").await;
    let revision = mcp
        .batch(
            &project,
            json!([
                {"op":"create_node","id":"flat","kind":"rectangle","parentId":"frame",
                 "props":{"width":0,"height":0}}
            ]),
        )
        .await;
    let local = service.source().unwrap();
    let origin = service.status().listener.unwrap();
    let (remote, _) = RemoteSource::connect(&origin, None).await.unwrap();
    let sources: [&dyn Source; 2] = [&*local, &remote];

    let mut files = Vec::new();
    for source in sources {
        let png = export(&project, "frame", revision, ExportFormat::Png);
        let png = source.export(&png).await.unwrap();
        let info = png::Decoder::new(std::io::Cursor::new(&png))
            .read_info()
            .unwrap();
        assert_eq!((info.info().width, info.info().height), (320, 200));
        let svg = export(&project, "frame", revision, ExportFormat::Svg);
        let svg = String::from_utf8(source.export(&svg).await.unwrap()).unwrap();
        assert!(
            svg.starts_with("<svg") && svg.contains("Crème brûlée"),
            "{svg}"
        );
        files.push((png, svg));

        for (node, revision, code) in [
            ("gone", revision, "NODE_NOT_FOUND"),
            ("page", revision, "EXPORT_UNSUPPORTED"),
            ("flat", revision, "EMPTY_BOUNDS"),
            ("frame", revision - 1, "REVISION_UNAVAILABLE"),
        ] {
            let wrong = export(&project, node, revision, ExportFormat::Png);
            let error = source.export(&wrong).await.unwrap_err();
            assert_eq!(error.code, code, "{error}");
            assert!(!error.message.is_empty());
        }
        let missing = export("p_missing", "frame", 1, ExportFormat::Svg);
        let error = source.export(&missing).await.unwrap_err();
        assert_eq!(error.code, "PROJECT_NOT_FOUND");
    }
    assert_eq!(files[0], files[1]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_export_needs_no_listener() {
    let root = tempfile::tempdir().unwrap();
    let mut service = started(root.path(), Some(0)).await;
    let project = Mcp::connect(&service).await.project("quiet").await;
    service
        .apply(support::local(root.path(), None))
        .await
        .unwrap();
    assert!(service.status().listener.is_none());
    let request = export(&project, "text", 1, ExportFormat::Svg);
    let source = service.source().unwrap();
    assert!(!source.export(&request).await.unwrap().is_empty());
}

/// A server that says it is FAgent and answers every export request with `answer`.
async fn answering(answer: serde_json::Value) -> RemoteSource {
    use axum::{routing::get, routing::post, Json, Router};
    let viewer = json!({"readOnly":false,"server":{"name":"FAgent","version":"1"}});
    let app = Router::new()
        .route("/api/v1/viewer", get(|| async { Json(viewer) }))
        .route(
            "/api/v1/viewer/auth",
            get(|| async { Json(json!({"required":false})) }),
        )
        .route(
            "/api/v1/projects/{project}/exports",
            post(|| async { Json(answer) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    RemoteSource::connect(&origin, None).await.unwrap().0
}

#[tokio::test]
async fn an_answer_without_an_export_is_an_error() {
    for answer in [
        json!({"exports":[]}),
        json!({"exports":{}}),
        json!({"exports":"none"}),
        json!({"exports":[null]}),
        json!({}),
        json!([]),
        json!(null),
        json!(7),
    ] {
        let source = answering(answer.clone()).await;
        let request = export("p", "frame", 1, ExportFormat::Png);
        // On its own task: a panic is a failure of this case, not of the test.
        let result = tokio::spawn(async move { source.export(&request).await }).await;
        let error = result
            .unwrap_or_else(|_| panic!("{answer} panics"))
            .unwrap_err();
        assert_eq!(error.code, "INVALID_RESPONSE", "{answer}");
    }
}
