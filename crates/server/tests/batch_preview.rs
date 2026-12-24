//! `preview` on `apply_batch` and `apply_batch_file`: the commit is what it is without it, and
//! one image of the root frames the batch changed comes back in the same result.
#[allow(dead_code)]
mod export_support;
#[allow(dead_code)]
mod native_support;
use base64::{engine::general_purpose::STANDARD, Engine};
use export_support::{decode, pixel};
use native_support::Server;
use serde_json::{json, Value};

const RED: [u8; 4] = [239, 68, 68, 255];
const BLUE: [u8; 4] = [37, 99, 235, 255];
const GREEN: [u8; 4] = [22, 163, 74, 255];

fn screen(id: &str, width: u32, height: u32, fill: &str) -> Value {
    json!({"op":"create_node","id":id,"kind":"frame","parentId":"page","props":{"width":width,"height":height,"fill":fill}})
}

fn screens() -> Value {
    json!([
        {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{"name":"Home"}},
        screen("home", 40, 60, "#ef4444"),
        screen("menu", 40, 60, "#2563eb"),
        screen("help", 30, 40, "#16a34a"),
        {"op":"create_node","id":"box","kind":"rectangle","parentId":"help","props":{"width":10,"height":10,"fill":"#ef4444"}},
    ])
}

fn paint(id: &str, fill: &str) -> Value {
    json!([{"op":"update_node","id":id,"merge":true,"props":{"fill":fill}}])
}

type Image = (u32, u32, Vec<u8>);

/// Applies `operations` with `extra` arguments: the structured result and the image.
async fn apply(
    s: &Server,
    p: &str,
    revision: u64,
    operations: Value,
    extra: Value,
) -> (Value, Option<Image>) {
    let mut args = json!({"projectId":p,"expectedRevision":revision,"idempotencyKey":format!("k{revision}"),"operations":operations});
    let extra = extra.as_object().unwrap().clone();
    args.as_object_mut().unwrap().extend(extra);
    parts(&s.result("apply_batch", args).await)
}

fn parts(result: &Value) -> (Value, Option<Image>) {
    let blocks = result["content"].as_array().unwrap();
    let text: Value = serde_json::from_str(blocks[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text, result["structuredContent"]);
    assert!(blocks.len() <= 2);
    let image = blocks.get(1).map(|block| {
        assert_eq!(
            (&block["type"], &block["mimeType"]),
            (&json!("image"), &json!("image/png"))
        );
        decode(&STANDARD.decode(block["data"].as_str().unwrap()).unwrap())
    });
    (text, image)
}

fn without_preview(mut result: Value) -> Value {
    result.as_object_mut().unwrap().remove("preview").unwrap();
    result
}

#[tokio::test]
async fn the_screens_just_written_come_back_as_one_image_of_the_commit() {
    let s = Server::start().await;
    let p = s.project().await;
    let ask = json!({"preview":256});
    let (done, image) = apply(&s, &p, 0, screens(), ask.clone()).await;
    assert_eq!(done["committedRevision"], 1, "{done}");
    assert_eq!(
        done["preview"],
        json!({"revision":1,"nodeIds":["home","menu","help"],"width":118,"height":60,"scale":1.0,"warnings":{"total":0,"items":[]}})
    );
    let image = image.unwrap();
    assert_eq!((image.0, image.1), (118, 60));
    assert_eq!(pixel(&image, 20, 30), RED);
    assert_eq!(pixel(&image, 44 + 20, 30), BLUE);
    assert_eq!(pixel(&image, 88 + 20, 30), GREEN);
    // Between the screens and below the shorter one: neutral, so a white screen has an edge.
    assert_eq!(pixel(&image, 42, 30), [128, 128, 128, 255]);
    assert_eq!(pixel(&image, 88 + 20, 50), [128, 128, 128, 255]);

    // One screen edited: only that one, larger previews never enlarge it.
    let (done, image) = apply(&s, &p, 1, paint("box", "#2563eb"), json!({"preview":2048})).await;
    assert_eq!(
        done["preview"],
        json!({"revision":2,"nodeIds":["help"],"width":30,"height":40,"scale":1.0,"warnings":{"total":0,"items":[]}})
    );
    assert_eq!(pixel(&image.unwrap(), 5, 5), BLUE);

    // Nothing visible left of the change: no image, and that is said.
    let note = json!([{"op":"create_note","id":"n","nodeId":"box","text":"Sticky"}]);
    let (done, image) = apply(&s, &p, 2, note, ask).await;
    assert_eq!(done["preview"], json!({"revision":3,"nodeIds":[]}));
    assert!(image.is_none());
}

#[tokio::test]
async fn a_batch_without_the_option_and_a_failed_one_answer_as_before() {
    let s = Server::start().await;
    let (with, without) = (s.project().await, {
        let other = json!({"slug":"other","name":"Other"});
        let other = s.call("create_project", other).await;
        other["projectId"].as_str().unwrap().to_owned()
    });
    let (seen, _) = apply(&s, &with, 0, screens(), json!({"preview":300})).await;
    let (plain, none) = apply(&s, &without, 0, screens(), json!({})).await;
    assert!(none.is_none());
    assert!(plain.get("preview").is_none(), "{plain}");
    let mut seen = without_preview(seen);
    seen["projectId"] = json!(without);
    assert_eq!(seen.to_string(), plain.to_string());

    let bad = json!([{"op":"update_node","id":"gone","props":{}}]);
    let (failed, none) = apply(&s, &with, 1, bad.clone(), json!({"preview":300})).await;
    let (same, _) = apply(&s, &with, 1, bad, json!({})).await;
    assert_eq!(failed, same, "an invalid batch has no preview");
    assert!(none.is_none() && failed["error"]["code"].is_string());
    for edge in [json!(255), json!(2049), json!("512"), json!(null)] {
        let ask = json!({"preview":edge});
        let (bad, _) = apply(&s, &with, 1, paint("home", "#000"), ask).await;
        assert_eq!(bad["error"]["code"], "INVALID_REQUEST", "{bad}");
        if edge.is_number() {
            assert_eq!(bad["error"]["field"], "preview", "{bad}");
        }
    }
    let outline = s.call("get_outline", json!({"projectId":with})).await;
    assert_eq!(outline["revision"], 1, "nothing was committed: {outline}");
}

#[tokio::test]
async fn a_replay_shows_the_commit_it_repeats_not_the_latest_one() {
    let s = Server::start().await;
    let p = s.project().await;
    apply(&s, &p, 0, screens(), json!({})).await;
    let (first, _) = apply(&s, &p, 1, paint("home", "#2563eb"), json!({})).await;
    assert_eq!(first["committedRevision"], 2);
    // A later commit removes a screen and repaints the one the batch changed.
    let later = json!([{"op":"update_node","id":"home","merge":true,"props":{"fill":"#16a34a"}},{"op":"delete_subtree","id":"menu"}]);
    apply(&s, &p, 2, later, json!({})).await;

    let (again, image) = apply(&s, &p, 1, paint("home", "#2563eb"), json!({"preview":256})).await;
    assert_eq!(again["replayed"], true, "{again}");
    assert_eq!(again["committedRevision"], 2);
    assert_eq!(again["preview"]["revision"], 2);
    assert_eq!(again["preview"]["nodeIds"], json!(["home"]));
    assert_eq!(pixel(&image.unwrap(), 5, 5), BLUE);
    let mut first = first;
    first["replayed"] = json!(true);
    assert_eq!(without_preview(again), first);

    // The replay of a deletion still knows which screen lost the node.
    let gone = json!([{"op":"delete_subtree","id":"box"}]);
    apply(&s, &p, 3, gone.clone(), json!({})).await;
    apply(&s, &p, 4, paint("home", "#000000"), json!({})).await;
    let (again, _) = apply(&s, &p, 3, gone, json!({"preview":256})).await;
    assert_eq!(again["preview"]["nodeIds"], json!(["help"]), "{again}");
    assert_eq!(again["preview"]["revision"], 4);
}

#[tokio::test]
async fn a_dry_run_says_there_is_nothing_to_show_and_commits_nothing() {
    let s = Server::start().await;
    let p = s.project().await;
    let ask = json!({"dryRun":true,"preview":256});
    let (dry, image) = apply(&s, &p, 0, screens(), ask).await;
    let (plain, _) = apply(&s, &p, 0, screens(), json!({"dryRun":true})).await;
    assert_eq!(dry["preview"]["error"]["code"], "PREVIEW_UNAVAILABLE");
    assert!(image.is_none());
    assert_eq!(without_preview(dry), plain);
    let (done, image) = apply(&s, &p, 0, screens(), json!({"preview":256})).await;
    assert_eq!(done["committedRevision"], 1, "the key is unused: {done}");
    assert!(image.is_some());
}

#[tokio::test]
async fn frames_past_the_limit_and_masters_without_a_size_are_named() {
    let s = Server::start().await;
    let p = s.project().await;
    let mut ops = vec![
        json!({"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}}),
        json!({"op":"create_node","id":"chip","kind":"frame","parentId":"page","props":{"component":{"name":"Chip"},"width":"hug","height":"hug","layout":{"mode":"row","padding":2}}}),
        json!({"op":"create_node","id":"chip-box","kind":"rectangle","parentId":"chip","props":{"width":4,"height":4,"fill":"#ef4444"}}),
    ];
    ops.extend((0..9).map(|i| screen(&format!("s{i}"), 10, 10, "#2563eb")));
    let (done, image) = apply(&s, &p, 0, json!(ops), json!({"preview":256})).await;
    let shown: Vec<_> = (0..8).map(|i| format!("s{i}")).collect();
    assert_eq!(done["preview"]["nodeIds"], json!(shown), "{done}");
    assert_eq!(done["preview"]["omitted"], json!(["s8", "chip"]));
    assert!(done["preview"].get("omittedCount").is_none());
    assert_eq!(image.unwrap().0, 8 * 10 + 7 * 4);

    let more: Vec<_> = (0..30)
        .map(|i| screen(&format!("t{i}"), 10, 10, "#2563eb"))
        .collect();
    let (done, _) = apply(&s, &p, 1, json!(more), json!({"preview":256})).await;
    assert_eq!(done["preview"]["omitted"].as_array().unwrap().len(), 20);
    assert_eq!(done["preview"]["omittedCount"], 22);

    // The master alone: nothing it could be shown in was changed or shows it.
    let (done, image) = apply(
        &s,
        &p,
        2,
        paint("chip-box", "#000000"),
        json!({"preview":256}),
    )
    .await;
    assert_eq!(
        done["preview"],
        json!({"revision":3,"nodeIds":[],"omitted":["chip"]})
    );
    assert!(image.is_none());
}

/// Above 20 changed IDs the result counts them, but the picture is chosen from all of them:
/// the screen that sorts last is shown too.
#[tokio::test]
async fn a_batch_too_long_to_list_still_shows_every_screen_it_changed() {
    let s = Server::start().await;
    let p = s.project().await;
    let mut operations = screens();
    let boxes = (0..24).map(|i| {
        json!({"op":"create_node","id":format!("a{i:02}"),"kind":"rectangle","parentId":"home",
            "props":{"width":4,"height":4,"fill":"#2563eb"}})
    });
    operations.as_array_mut().unwrap().extend(boxes);
    let (done, image) = apply(&s, &p, 0, operations, json!({"preview":256})).await;
    assert_eq!(done["changedCount"], 29, "{done}");
    assert!(done.get("changedIds").is_none(), "{done}");
    assert!(done.get("collateralIds").is_none(), "{done}");
    assert_eq!(done["preview"]["nodeIds"], json!(["home", "menu", "help"]));
    assert!(image.is_some());
    // A deleted screen has no picture; the others did not change.
    let gone = json!([{"op":"delete_subtree","id":"home"}]);
    let (done, _) = apply(&s, &p, 1, gone, json!({"preview":256})).await;
    assert!(done["changedCount"].as_u64().unwrap() > 20, "{done}");
    assert_eq!(done["preview"]["nodeIds"], json!([]), "{done}");
}

#[tokio::test]
async fn a_batch_file_previews_like_an_inline_batch() {
    let s = Server::start().await;
    let p = s.project().await;
    let source = "page#page \"Home\"\n  frame#home 40x60 fill=#ef4444\n";
    let inbox = s.root.path().join("data/native/inbox");
    std::fs::write(inbox.join("home.ocd"), source).unwrap();
    let args = json!({"projectId":p,"idempotencyKey":"file","path":"home.ocd","preview":256});
    let (done, image) = parts(&s.result("apply_batch_file", args).await);
    assert_eq!(done["committedRevision"], 1, "{done}");
    assert_eq!(done["preview"]["nodeIds"], json!(["home"]));
    assert_eq!(pixel(&image.unwrap(), 5, 5), RED);
}
