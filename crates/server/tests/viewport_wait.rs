//! `get_design_context {viewports, waitMs}`: a cold read returns its bounds in one call. Ready
//! jobs come from the native renderer; a worker that never answers stands in for slow ones.
mod fake_worker;
#[allow(dead_code)]
#[path = "native_support/mod.rs"]
mod native_support;
#[allow(dead_code)]
mod support;
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use support::Server;

fn design() -> Value {
    json!([
        {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
        {"op":"create_node","id":"frame","kind":"frame","parentId":"page","props":{"width":320,"height":200,"layout":{"mode":"column"}}},
        {"op":"create_node","id":"bar","kind":"rectangle","parentId":"frame","props":{"width":"fill","height":20}}
    ])
}

fn args(p: &str, wait: Value) -> Value {
    let mut args = json!({"projectId":p,"frameId":"frame","viewports":[{"width":320,"height":200},{"width":240,"height":200}]});
    if !wait.is_null() {
        args["waitMs"] = wait;
    }
    args
}

#[tokio::test]
async fn a_cold_read_returns_every_bound_in_one_call() {
    let s = native_support::Server::start().await;
    let p = s.project().await;
    // Through storage, so that no prerender makes the frame's jobs before the read.
    let request =
        json!({"projectId":p,"expectedRevision":0,"idempotencyKey":"design","operations":design()});
    let request = serde_json::from_value(request).unwrap();
    let project = p.clone();
    s.state
        .db(move |store| store.open_project(&project)?.apply_batch(request))
        .await
        .unwrap();
    let mut first = args(&p, json!(10_000));
    first["limit"] = json!(1);
    let page = s.call("get_design_context", first.clone()).await;
    assert_eq!(page["computed"]["status"], "ready", "{page}");
    assert_eq!(page["reflow"], true);
    // The wait is no part of the read's identity: the next page may leave it out.
    first.as_object_mut().unwrap().remove("waitMs");
    first["cursor"] = page["nextCursor"].clone();
    let rest = s.call("get_design_context", first).await;
    assert_eq!(rest["nodes"][0]["id"], "bar", "{rest}");
    let bounds = &rest["nodes"][0]["computedBounds"];
    assert_eq!(bounds[0]["width"].as_f64(), Some(320.0));
    assert_eq!(bounds[1]["width"].as_f64(), Some(240.0));
    // Ready jobs are read as before, and the answer is the one a repeated read gives.
    let waited = s.call("get_design_context", args(&p, json!(10_000))).await;
    assert_eq!(
        waited,
        s.call("get_design_context", args(&p, Value::Null)).await
    );
    let mut ocd = args(&p, json!(10_000));
    ocd["nodeFormat"] = json!("ocd");
    let ocd = s.call("get_design_context", ocd).await;
    let text = ocd["source"].as_str().unwrap();
    assert!(
        text.ends_with("    rect#bar w=fill h=20 // bounds=0,0,320,20;0,0,240,20\n"),
        "{text}"
    );
    assert!(ocd["computed"]["boundsFormat"].is_string());
}

/// With the queue full of what others asked for, a waiting read waits for places in it.
#[tokio::test]
async fn a_waiting_read_waits_for_places_in_a_queue_that_is_full() {
    let workspace = fake_worker::workspace();
    let s = Server::configured(|c| c.workspace = workspace.path().into()).await;
    let p = s.project().await;
    let frame = |id: &str| json!({"op":"create_node","id":id,"kind":"frame","parentId":"page","props":{"width":320,"height":200}});
    let page = json!({"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}});
    let request = json!({"projectId":p,"expectedRevision":0,"idempotencyKey":"design",
        "operations":[page, frame("frame"), frame("slow"), frame("brief")]});
    let request = serde_json::from_value(request).unwrap();
    let project = p.clone();
    s.state
        .db(move |store| store.open_project(&project)?.apply_batch(request))
        .await
        .unwrap();
    let render = |id: &str, width: u32| {
        s.call(
            "render_frame",
            json!({"projectId":p,"revision":1,"frameId":id,"viewport":{"width":width,"height":10}}),
        )
    };
    assert_eq!(render("slow", 1).await["status"], "pending");
    let mut width = 1;
    while render("brief", width).await["error"]["code"] != "QUEUE_FULL" {
        width += 1;
        assert!(width < 12);
    }
    let (full, _) = timed(&s, args(&p, Value::Null)).await;
    assert_eq!(full["computed"]["status"], "failed", "{full}");
    let (ready, _) = timed(&s, args(&p, json!(10_000))).await;
    assert_eq!(ready["computed"]["status"], "ready", "{ready}");
}

/// A server whose worker never answers, with the design committed through storage.
async fn hanging(job_timeout: Duration) -> (tempfile::TempDir, Server, String) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("worker")).unwrap();
    let script = "await new Promise(()=>setInterval(()=>{},1000));";
    std::fs::write(dir.path().join("worker/cli.mjs"), script).unwrap();
    let workspace = dir.path().to_path_buf();
    let s = Server::configured(|c| {
        c.workspace = workspace;
        c.job_timeout = job_timeout;
    })
    .await;
    let p = s.project().await;
    let request =
        json!({"projectId":p,"expectedRevision":0,"idempotencyKey":"design","operations":design()});
    let request = serde_json::from_value(request).unwrap();
    let project = p.clone();
    s.state
        .db(move |store| store.open_project(&project)?.apply_batch(request))
        .await
        .unwrap();
    (dir, s, p)
}

async fn timed(s: &Server, args: Value) -> (Value, Duration) {
    let start = Instant::now();
    let page = s.call("get_design_context", args).await;
    (page, start.elapsed())
}

#[tokio::test]
async fn one_deadline_covers_all_viewports_and_leaves_the_pending_answer_as_it_was() {
    let (_dir, s, p) = hanging(Duration::from_secs(30)).await;
    let (pending, _) = timed(&s, args(&p, Value::Null)).await;
    assert_eq!(pending["computed"]["status"], "pending", "{pending}");
    let (zero, took) = timed(&s, args(&p, json!(0))).await;
    assert_eq!(zero, pending);
    assert!(took < Duration::from_millis(1_000), "{took:?}");
    let (waited, took) = timed(&s, args(&p, json!(1_500))).await;
    assert_eq!(waited, pending);
    // Two viewports, one wait.
    assert!(took >= Duration::from_millis(1_500), "{took:?}");
    assert!(took < Duration::from_millis(2_900), "{took:?}");
}

#[tokio::test]
async fn a_waiting_read_keeps_its_revision_and_ends_on_shutdown() {
    let (_dir, s, p) = hanging(Duration::from_secs(30)).await;
    let s = std::sync::Arc::new(s);
    let waiter = {
        let (s, p) = (s.clone(), p.clone());
        tokio::spawn(async move { timed(&s, args(&p, json!(10_000))).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    let edit = json!([{"op":"update_node","id":"bar","props":{"height":30}}]);
    assert_eq!(s.batch(&p, 1, "edit", edit).await["committedRevision"], 2);
    assert!(!waiter.is_finished());
    s.state.begin_shutdown();
    let (page, took) = waiter.await.unwrap();
    assert_eq!(page["computed"]["status"], "pending", "{page}");
    assert_eq!(page["revision"], 1);
    assert_eq!(page["nodes"][1]["props"]["height"], 20);
    assert!(took < Duration::from_secs(8), "{took:?}");
}

#[tokio::test]
async fn failed_and_rejected_jobs_end_the_wait() {
    let (_dir, s, p) = hanging(Duration::from_millis(400)).await;
    let (failed, took) = timed(&s, args(&p, json!(10_000))).await;
    assert_eq!(failed["computed"]["status"], "failed", "{failed}");
    for item in failed["computed"]["viewports"].as_array().unwrap() {
        assert_eq!(item["error"]["code"], "JOB_TIMEOUT", "{item}");
    }
    assert!(failed["reflow"].is_null());
    assert!(took < Duration::from_secs(8), "{took:?}");

    let (_dir, s, p) = hanging(Duration::from_secs(30)).await;
    for width in 400..410 {
        s.call("render_frame", json!({"projectId":p,"revision":1,"frameId":"frame","viewport":{"width":width,"height":200}})).await;
    }
    let (full, _) = timed(&s, args(&p, json!(300))).await;
    for item in full["computed"]["viewports"].as_array().unwrap() {
        assert_eq!(item["error"]["code"], "QUEUE_FULL", "{full}");
        assert_eq!(item["error"]["retryable"], true);
    }
}

#[tokio::test]
async fn wait_ms_is_bounded_and_needs_viewports() {
    let (_dir, s, p) = hanging(Duration::from_secs(30)).await;
    for wait in [json!(10_001), json!(-1), json!(1.5), json!("100")] {
        let page = s.call("get_design_context", args(&p, wait)).await;
        assert_eq!(page["error"]["code"], "INVALID_REQUEST", "{page}");
    }
    for (tool, args) in [
        (
            "get_design_context",
            json!({"projectId":p,"frameId":"frame","waitMs":100}),
        ),
        (
            "get_subtree",
            json!({"projectId":p,"nodeId":"frame","waitMs":100}),
        ),
    ] {
        let page = s.call(tool, args).await;
        assert_eq!(page["error"]["code"], "INVALID_REQUEST", "{page}");
    }
}
