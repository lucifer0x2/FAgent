//! A batch `preview` whose frames are slow, cannot be painted or never finish: the commit
//! stands, and the result tells every frame's fate.
#[allow(dead_code)]
mod export_support;
mod fake_worker;
#[allow(dead_code)]
mod support;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use support::Server;

async fn server() -> (tempfile::TempDir, Arc<Server>, String) {
    let workspace = fake_worker::workspace();
    let s = Server::configured(|c| {
        c.workspace = workspace.path().into();
        // Longer than a preview waits.
        c.job_timeout = Duration::from_secs(12);
    })
    .await;
    let p = s.project().await;
    (workspace, Arc::new(s), p)
}

fn screens(ids: &[&str]) -> Value {
    let mut ops =
        vec![json!({"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}})];
    ops.extend(ids.iter().map(|id| json!({"op":"create_node","id":id,"kind":"frame","parentId":"page","props":{"width":100,"height":50}})));
    json!(ops)
}

async fn apply(s: &Server, p: &str, revision: u64, operations: Value) -> (Value, Option<Vec<u8>>) {
    let args = json!({"projectId":p,"expectedRevision":revision,"idempotencyKey":format!("k{revision}"),"operations":operations,"preview":512});
    let result = s
        .rpc("tools/call", json!({"name":"apply_batch","arguments":args}))
        .await;
    let image = result["content"].get(1);
    let image = image.map(|i| STANDARD.decode(i["data"].as_str().unwrap()).unwrap());
    (result["structuredContent"].clone(), image)
}

#[tokio::test]
async fn frames_that_fail_are_told_apart_and_the_others_are_shown() {
    let (_dir, s, p) = server().await;
    let ids = ["one", "unpaintable", "broken", "two"];
    let (done, image) = apply(&s, &p, 0, screens(&ids)).await;
    assert_eq!(done["committedRevision"], 1, "{done}");
    let preview = &done["preview"];
    assert_eq!(preview["nodeIds"], json!(["one", "two"]), "{preview}");
    assert_eq!(
        (&preview["width"], &preview["height"]),
        (&json!(208), &json!(50))
    );
    let failed = preview["failed"].as_array().unwrap();
    assert_eq!(failed.len(), 2);
    assert_eq!(failed[0]["nodeId"], "unpaintable");
    assert_eq!(failed[0]["error"]["code"], "RESOURCE_NOT_READY");
    assert_eq!(failed[1]["nodeId"], "broken");
    assert_eq!(failed[1]["error"]["code"], "LAYOUT_WORKER_FAILED");
    assert!(preview.get("pending").is_none(), "{preview}");
    assert_eq!(export_support::decode(&image.unwrap()).0, 208);
}

#[tokio::test]
async fn a_picture_shows_its_commit_when_another_lands_while_it_renders() {
    let (_dir, s, p) = server().await;
    let writer = {
        let (s, p) = (s.clone(), p.clone());
        tokio::spawn(async move { apply(&s, &p, 0, screens(&["slow"])).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!writer.is_finished());
    let resize = json!([{"op":"update_node","id":"slow","props":{"width":30,"height":20}}]);
    let later = s.batch(&p, 1, "later", resize).await;
    assert_eq!(later["committedRevision"], 2, "{later}");
    let (done, image) = writer.await.unwrap();
    assert_eq!(done["committedRevision"], 1);
    assert_eq!(done["preview"]["revision"], 1, "{done}");
    let image = export_support::decode(&image.unwrap());
    assert_eq!(
        (image.0, image.1),
        (100, 50),
        "the size it was committed with"
    );
}

/// The wait is bounded, and what is not ready is named so the agent can ask for it: at the
/// committed revision, never a later one.
#[tokio::test]
async fn frames_that_take_too_long_are_pending_and_the_commit_stands() {
    let (_dir, s, p) = server().await;
    let started = std::time::Instant::now();
    let (done, image) = apply(&s, &p, 0, screens(&["one", "hang", "late"])).await;
    let took = started.elapsed();
    assert!(took >= Duration::from_secs(9), "{took:?}");
    assert!(took < Duration::from_secs(15), "{took:?}");
    assert_eq!(done["committedRevision"], 1, "{done}");
    assert_eq!(done["preview"]["nodeIds"], json!(["one"]));
    assert_eq!(done["preview"]["pending"], json!(["hang", "late"]));
    assert!(image.is_some());
    let outline = s.call("get_outline", json!({"projectId":p})).await;
    assert_eq!(outline["revision"], 1);

    // As the authoring guide says, once the frame that hangs has timed out.
    let revision = &done["preview"]["revision"];
    let ask = json!({"projectId":p,"nodeIds":["late"],"preview":256,"revision":revision});
    let late = s.call("export_nodes", ask.clone()).await;
    assert_eq!(late["preview"]["nodeIds"], json!(["late"]), "{late}");
    assert_eq!(late["revision"], 1);
    let resize = json!([{"op":"update_node","id":"late","props":{"width":30}}]);
    s.batch(&p, 1, "later", resize).await;
    let refused = s.call("export_nodes", ask).await;
    assert_eq!(refused["error"]["code"], "REVISION_UNAVAILABLE");
}

/// The queue is full of what others asked for before the batch comes, so none of its frames has
/// a place at first: the call waits for one instead of answering at once without a picture.
#[tokio::test]
async fn a_batch_waits_for_places_in_a_queue_that_is_full() {
    let (_dir, s, p) = server().await;
    // The first is computed while the queue behind it fills.
    s.batch(&p, 0, "slow", screens(&["slow"])).await;
    let mut brief = screens(&["brief"]);
    brief.as_array_mut().unwrap().remove(0);
    s.batch(&p, 1, "brief", brief).await;
    let mut asked = 0;
    loop {
        asked += 1;
        let args = json!({"projectId":p,"revision":2,"frameId":"brief","viewport":{"width":asked,"height":10}});
        let job = s.call("render_frame", args).await;
        if job["error"]["code"] == "QUEUE_FULL" {
            break;
        }
        assert_eq!(job["status"], "pending", "{job}");
        assert!(asked < 12);
    }
    let ids = ["f0", "f1", "f2"];
    let mut operations = screens(&ids);
    operations.as_array_mut().unwrap().remove(0);
    let (done, image) = apply(&s, &p, 2, operations).await;
    assert_eq!(done["preview"]["nodeIds"], json!(ids), "{done}");
    assert!(done["preview"].get("pending").is_none(), "{done}");
    assert!(image.is_some());
}

/// Five other renders and the first four frames fill the queue, so the last four are refused
/// at first; they are asked for again once the frames before them are done.
#[tokio::test]
async fn a_full_queue_delays_frames_and_loses_none() {
    let (_dir, s, p) = server().await;
    s.batch(&p, 0, "slow", screens(&["slow"])).await;
    for width in 1..=5 {
        let args = json!({"projectId":p,"revision":1,"frameId":"slow","viewport":{"width":width,"height":10}});
        let job = s.call("render_frame", args).await;
        assert_eq!(job["status"], "pending", "{job}");
    }
    let ids: Vec<_> = (0..8).map(|i| format!("f{i}")).collect();
    let ids: Vec<_> = ids.iter().map(String::as_str).collect();
    let mut operations = screens(&ids);
    operations.as_array_mut().unwrap().remove(0);
    let (done, _) = apply(&s, &p, 1, operations).await;
    assert_eq!(done["preview"]["nodeIds"], json!(ids), "{done}");
    assert!(done["preview"].get("failed").is_none(), "{done}");
}
