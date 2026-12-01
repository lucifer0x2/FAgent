//! Task 39 (FB-16/FB-48): render and read a past revision on the native (vello) backend.
#[allow(dead_code)]
mod native_support;
use fagent_server::{router, AppState, Config};
use fagent_storage::Store;
use native_support::{design, native, Mcp, Server};
use serde_json::{json, Value};
use std::path::Path;

async fn png(s: &Mcp, job: &Value) -> Vec<u8> {
    let id = job["jobId"].as_str().unwrap();
    let url = format!("{}/api/v1/jobs/{id}/image", s.url);
    let response = s.client.get(url).send().await.unwrap();
    assert!(response.status().is_success(), "{job}");
    response.bytes().await.unwrap().to_vec()
}

async fn reads(s: &Mcp, p: &str, revision: u64) -> (Value, Value, Value, Value) {
    let find = json!({"projectId":p,"kinds":["text","frame"],"limit":1,"revision":revision});
    let first = s.call("find_nodes", find.clone()).await;
    let mut next = find;
    next["cursor"] = first["nextCursor"].clone();
    let second = s.call("find_nodes", next).await;
    let context = json!({"projectId":p,"frameId":"frame","revision":revision});
    let context = s.call("get_design_context", context).await;
    let outline = json!({"projectId":p,"revision":revision});
    let outline = s.call("get_outline", outline).await;
    (first, second, context, outline)
}

/// A second server, with an empty job table, over a consistent copy of `data`.
/// Its public base URL is `base`, so asset and font URLs in the scene input match.
async fn fresh_copy(data: &Path, slug: &str, into: &Path, base: &str) -> (Mcp, AppState) {
    let copy = into.join("data").join(slug);
    std::fs::create_dir_all(copy.join("assets")).unwrap();
    let source = rusqlite::Connection::open(data.join(slug).join("db.sql")).unwrap();
    let target = copy.join("db.sql");
    source
        .execute("VACUUM INTO ?1", [target.to_str().unwrap()])
        .unwrap();
    let store = Store::open(into.join("data")).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut config = Config::for_backend(into.into(), port, native());
    config.node = into.join("no-node").to_string_lossy().into_owned();
    let url = std::mem::replace(&mut config.base_url, base.to_owned());
    let state = AppState::new(store, config);
    let app = router(state.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (Mcp::connect(url).await, state)
}

#[tokio::test]
async fn a_past_revision_renders_and_reads_as_it_did_when_current() {
    let s = Server::start().await;
    let p = s.project().await;
    assert_eq!(s.batch(&p, 0, design()).await["committedRevision"], 1);
    let then = s.render(&p, 1, "default").await;
    assert_eq!(then["status"], "ready", "{then}");
    let then_png = png(&s, &then).await;
    let then_reads = reads(&s, &p, 1).await;
    assert!(then_reads.0["nextCursor"].is_string(), "{}", then_reads.0);

    let later = json!([
        {"op":"update_node","id":"text","props":{"text":"Changed later"}},
        {"op":"create_node","id":"extra","kind":"rectangle","parentId":"frame","props":{"width":20,"height":20,"fill":"#ff0000"}}
    ]);
    assert_eq!(s.batch(&p, 1, later).await["committedRevision"], 2);
    let delete = json!([{"op":"delete_subtree","id":"text"}]);
    assert_eq!(s.batch(&p, 2, delete).await["committedRevision"], 3);

    // AC1: the same job identity, and the same reads (AC2), page 2 included.
    let again = s.render(&p, 1, "default").await;
    assert_eq!(again["sceneKey"], then["sceneKey"], "{again}");
    assert_eq!(again["revision"], 1);
    assert_eq!(reads(&s, &p, 1).await, then_reads);
    assert_ne!(
        s.render(&p, 3, "default").await["sceneKey"],
        then["sceneKey"]
    );

    // AC3: outside the window.
    let outside =
        json!({"projectId":p,"revision":4,"frameId":"frame","viewport":{"width":320,"height":200}});
    let outside = s.call("render_frame", outside).await;
    assert_eq!(
        outside["error"]["code"], "REVISION_UNAVAILABLE",
        "{outside}"
    );
    assert_eq!(outside["error"]["currentRevision"], 3, "{outside}");
    assert_eq!(outside["error"]["oldestRevision"], 0, "{outside}");
    assert_eq!(outside["error"]["field"], "revision", "{outside}");
    let export = json!({"projectId":p,"nodeIds":["frame"],"revision":1});
    let export = s.call("export_nodes", export).await;
    let message = export["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("by this tool"), "{export}");

    // AC1: a fresh server over the same stored data renders identical bytes.
    let temp = tempfile::tempdir().unwrap();
    let (fresh, _state) =
        fresh_copy(&s.root.path().join("data"), "native", temp.path(), &s.url).await;
    let rebuilt = fresh.render(&p, 1, "default").await;
    assert_eq!(rebuilt["status"], "ready", "{rebuilt}");
    assert_eq!(rebuilt["sceneKey"], then["sceneKey"]);
    assert_eq!(png(&fresh, &rebuilt).await, then_png);
    assert_eq!(reads(&fresh, &p, 1).await, then_reads);
}
