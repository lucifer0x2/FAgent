//! `inspect_layout` with a frame when its scene is slow, unpaintable or cannot be computed.
mod fake_worker;
#[allow(dead_code)]
mod support;
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use support::Server;

/// One frame per outcome, each with a text wider than its box, committed through storage so
/// no prerender runs.
async fn server() -> (tempfile::TempDir, Server, String) {
    let workspace = fake_worker::workspace();
    let s = Server::configured(|c| c.workspace = workspace.path().into()).await;
    let p = s.project().await;
    let mut ops =
        vec![json!({"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}})];
    for id in ["slow", "hang", "broken", "unpaintable"] {
        ops.push(json!({"op":"create_node","id":id,"kind":"frame","parentId":"page","props":{"width":100,"height":50}}));
        ops.push(json!({"op":"create_node","id":format!("{id}-text"),"kind":"text","parentId":id,"props":{"text":"0123456789","width":60,"height":20,"fontId":"font_bundled","fontSize":10,"lineHeight":12}}));
    }
    let request =
        json!({"projectId":p,"expectedRevision":0,"idempotencyKey":"first","operations":ops});
    let (id, request) = (p.clone(), serde_json::from_value(request).unwrap());
    s.state
        .db(move |store| store.open_project(&id)?.apply_batch(request))
        .await
        .unwrap();
    (workspace, s, p)
}

async fn inspect(s: &Server, p: &str, frame: &str, wait: Value) -> (Value, Duration) {
    let mut args =
        json!({"projectId":p,"revision":1,"frameId":frame,"viewport":{"width":100,"height":50}});
    if !wait.is_null() {
        args["waitMs"] = wait;
    }
    let started = Instant::now();
    (s.call("inspect_layout", args).await, started.elapsed())
}

#[tokio::test]
async fn a_slow_scene_is_waited_for_and_a_short_wait_continues_on_the_same_job() {
    let (_dir, s, p) = server().await;
    let (pending, took) = inspect(&s, &p, "slow", json!(100)).await;
    assert!(took < Duration::from_millis(900), "{took:?}");
    assert_eq!(pending["status"], "pending", "{pending}");
    let job = pending["jobId"].clone();
    assert!(job.is_string() && pending["sceneKey"].is_string());
    assert!(
        pending.get("nodes").is_none(),
        "not an empty scene: {pending}"
    );
    assert_eq!(pending["revision"], 1);

    let (ready, _) = inspect(&s, &p, "slow", Value::Null).await;
    assert_eq!(ready["status"], "ready", "{ready}");
    assert_eq!(ready["jobId"], job);
    assert_eq!(
        ready["nodes"],
        json!([
            ["slow", 0, 0, 100, 50],
            ["slow-text", 0, 0, 60, 20, [["0123456789", 0, 10, 100]]]
        ])
    );
    assert_eq!(ready["diagnostics"][0]["nodeId"], "slow-text", "{ready}");
    // The identity of the pending answer also serves the job mode.
    let by_job = json!({"projectId":p,"jobId":job,"sceneKey":pending["sceneKey"]});
    let by_job = s.call("inspect_layout", by_job).await;
    assert_eq!(by_job["nodes"][1]["lines"][0]["width"], 100, "{by_job}");
}

#[tokio::test]
async fn a_scene_without_a_png_is_shown_with_the_paint_error_and_not_made_again() {
    let (_dir, s, p) = server().await;
    let (shown, _) = inspect(&s, &p, "unpaintable", Value::Null).await;
    assert_eq!(shown["status"], "ready", "{shown}");
    assert_eq!(shown["imageError"]["code"], "RESOURCE_NOT_READY", "{shown}");
    assert!(shown.get("imageUrl").is_none(), "{shown}");
    assert_eq!(shown["nodes"].as_array().unwrap().len(), 2);
    let (again, _) = inspect(&s, &p, "unpaintable", Value::Null).await;
    assert_eq!(again, shown);
    // render_frame wants the PNG, so it still tries again.
    let render = json!({"projectId":p,"revision":1,"frameId":"unpaintable","viewport":{"width":100,"height":50}});
    let render = s.call("render_frame", render).await;
    assert_ne!(render["jobId"], shown["jobId"]);
}

#[tokio::test]
async fn a_failed_scene_says_why_and_is_tried_again() {
    let (_dir, s, p) = server().await;
    let (failed, _) = inspect(&s, &p, "broken", Value::Null).await;
    assert_eq!(failed["status"], "failed", "{failed}");
    assert_eq!(failed["error"]["code"], "LAYOUT_WORKER_FAILED", "{failed}");
    assert!(failed.get("nodes").is_none(), "{failed}");
    let (again, _) = inspect(&s, &p, "broken", Value::Null).await;
    assert_eq!(again["status"], "failed", "{again}");
    assert_ne!(again["jobId"], failed["jobId"]);
}

#[tokio::test]
async fn a_wait_ends_at_shutdown_with_the_pending_job() {
    let (_dir, s, p) = server().await;
    let s = std::sync::Arc::new(s);
    let waiter = {
        let (s, p) = (s.clone(), p.clone());
        tokio::spawn(async move { inspect(&s, &p, "hang", Value::Null).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!waiter.is_finished());
    s.state.begin_shutdown();
    let (pending, took) = waiter.await.unwrap();
    assert_eq!(pending["status"], "pending", "{pending}");
    assert!(took < Duration::from_secs(5), "{took:?}");
}
