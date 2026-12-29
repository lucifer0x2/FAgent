//! Above 20 changed IDs a batch result over MCP has `changedCount` and the changed nodes no
//! operation asked for, instead of `changedIds`; events, history and storage keep the list.
#[allow(dead_code)]
mod support;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::time::Duration;
use support::Server;

fn rect(id: &str, parent: &str) -> Value {
    json!({"op":"create_node","id":id,"kind":"rectangle","parentId":parent,
        "props":{"width":1,"height":1}})
}

/// A page with frame `f` holding `count` rectangles `r00`…
fn frame(count: usize) -> Value {
    let mut ops = vec![
        json!({"op":"create_node","id":"p","kind":"page","parentId":null,"props":{}}),
        json!({"op":"create_node","id":"f","kind":"frame","parentId":"p",
            "props":{"width":100,"height":100}}),
    ];
    ops.extend((0..count).map(|i| rect(&format!("r{i:02}"), "f")));
    json!(ops)
}

struct Project {
    server: Server,
    id: String,
}

impl Project {
    async fn with(operations: Value) -> Self {
        let server = Server::start().await;
        let id = server.project().await;
        let first = server.batch(&id, 0, "base", operations).await;
        assert_eq!(first["committedRevision"], 1, "{first}");
        Self { server, id }
    }

    async fn send(&self, tool: &str, key: &str, extra: Value) -> Value {
        let mut args = json!({"projectId":self.id,"idempotencyKey":key});
        let extra = extra.as_object().unwrap().clone();
        args.as_object_mut().unwrap().extend(extra);
        self.server.call(tool, args).await
    }

    /// The three fields of `batch` as a dry run, a commit and a replay, which agree, with the
    /// full list history keeps.
    async fn changed(&self, key: &str, batch: Value) -> (Value, Vec<String>) {
        let fields = |result: &Value| {
            assert!(result.get("error").is_none(), "{result}");
            let mut fields = json!({});
            for key in [
                "changedIds",
                "changedCount",
                "collateralIds",
                "collateralCount",
            ] {
                if let Some(value) = result.get(key) {
                    fields[key] = value.clone();
                }
            }
            fields
        };
        let mut dry = batch.clone();
        dry["dryRun"] = json!(true);
        let dry = self.send("apply_batch", key, dry).await;
        let committed = self.send("apply_batch", key, batch.clone()).await;
        let replayed = self.send("apply_batch", key, batch).await;
        assert_eq!(
            (&dry["dryRun"], &replayed["replayed"]),
            (&json!(true), &json!(true))
        );
        assert_eq!(fields(&dry), fields(&committed));
        assert_eq!(fields(&replayed), fields(&committed));
        let since = committed["committedRevision"].as_u64().unwrap() - 1;
        let changes = json!({"projectId":self.id,"sinceRevision":since,"limit":1});
        let changes = self.server.call("get_changes", changes).await;
        let ids = changes["commits"][0]["changedIds"]
            .as_array()
            .unwrap()
            .iter();
        let ids = ids.map(|id| id.as_str().unwrap().to_owned()).collect();
        (fields(&committed), ids)
    }
}

fn names(range: std::ops::Range<usize>) -> Vec<String> {
    range.map(|i| format!("r{i:02}")).collect()
}

#[tokio::test]
async fn twenty_ids_are_listed_and_twenty_one_are_counted() {
    let p = Project::with(frame(0)).await;
    let ops: Vec<Value> = (0..20).map(|i| rect(&format!("r{i:02}"), "f")).collect();
    let (fields, all) = p.changed("twenty", json!({ "operations": ops })).await;
    assert_eq!(fields, json!({"changedIds":names(0..20)}));
    assert_eq!(all.len(), 20);
    let ops: Vec<Value> = (20..41).map(|i| rect(&format!("r{i:02}"), "f")).collect();
    let (fields, all) = p.changed("more", json!({ "operations": ops })).await;
    // Every changed node was created here, so there is no collateral list.
    assert_eq!(fields, json!({"changedCount":21}));
    assert_eq!(all, names(20..41));
}

#[tokio::test]
async fn a_delete_tells_what_went_with_it() {
    let mut ops = frame(30);
    // Another screen links to the deleted one, and a note stands on a deleted node.
    ops.as_array_mut().unwrap().extend([
        json!({"op":"create_node","id":"home","kind":"frame","parentId":"p","props":{"width":9,"height":9}}),
        json!({"op":"create_node","id":"z-button","kind":"group","parentId":"home","props":{"links":[{"to":"f"}]}}),
        json!({"op":"create_note","id":"why","nodeId":"r00","text":"Why"}),
    ]);
    let p = Project::with(ops).await;
    let delete = json!({"operations":[{"op":"delete_subtree","id":"f"}]});
    let mut dry = delete.clone();
    dry["dryRun"] = json!(true);
    let preview = p.send("apply_batch", "delete", dry).await;
    assert_eq!(preview["deletedNoteIds"], json!(["why"]));
    let (fields, all) = p.changed("delete", delete).await;
    // f, its 30 rectangles, the button whose link is gone, and the note.
    assert_eq!(all.len(), 33, "{all:?}");
    // A cut list starts with what stays, here the button on another screen.
    let mut collateral = vec!["z-button".to_owned()];
    collateral.extend(names(0..19));
    assert_eq!(
        fields,
        json!({"changedCount":33,"collateralIds":collateral,"collateralCount":31})
    );
}

/// The answer belongs to the commit: what happens to the project later does not change it.
#[tokio::test]
async fn a_replay_answers_like_the_first_time_after_later_commits() {
    let mut ops = frame(30);
    ops.as_array_mut().unwrap().extend([
        json!({"op":"create_node","id":"home","kind":"frame","parentId":"p","props":{"width":9,"height":9}}),
        json!({"op":"create_node","id":"z","kind":"group","parentId":"home","props":{"links":[{"to":"f"}]}}),
    ]);
    let p = Project::with(ops).await;
    let delete = json!({"operations":[{"op":"delete_subtree","id":"f"}]});
    let first = p.send("apply_batch", "first", delete.clone()).await;
    assert_eq!(first["collateralIds"][0], "z", "{first}");
    // `z` goes too, and a node of the deleted frame is there again.
    let later = json!({"operations":[{"op":"delete_subtree","id":"z"}, rect("r07", "home")]});
    let later = p.send("apply_batch", "later", later).await;
    assert_eq!(later["committedRevision"], 3, "{later}");
    let mut again = p.send("apply_batch", "first", delete).await;
    assert_eq!(again["replayed"], true);
    again["replayed"] = json!(false);
    assert_eq!(again, first);
}

/// Tokens and styles have IDs of their own: one named like a node is another thing.
#[tokio::test]
async fn a_resource_named_like_a_changed_node_does_not_hide_it() {
    let mut ops = frame(24);
    ops.as_array_mut().unwrap().extend([
        rect("ink", "f"),
        json!({"op":"create_node","id":"g","kind":"group","parentId":"p","props":{}}),
        json!({"op":"create_node","id":"body","kind":"group","parentId":"p","props":{}}),
    ]);
    let p = Project::with(ops).await;
    let ops = json!({"operations":[{"op":"delete_subtree","id":"f"},
        {"op":"reorder_node","id":"g","index":1},
        {"op":"upsert_token","token":{"id":"ink","name":"Ink","type":"color","value":"#000"}},
        {"op":"upsert_style","style":{"id":"body","name":"Body","kind":"fill","value":"#000"}}]});
    let (fields, all) = p.changed("both", ops).await;
    // f, its 25 rectangles, g and `body`; `ink` and `body` stand for two things each.
    assert_eq!(all.len(), 28, "{all:?}");
    assert_eq!(fields["collateralCount"], 26, "{fields}");
    assert_eq!(fields["collateralIds"][0], "body", "{fields}");
    assert_eq!(fields["collateralIds"][1], "ink", "{fields}");
}

#[tokio::test]
async fn a_reorder_and_a_copy_tell_the_siblings_they_move() {
    let p = Project::with(frame(25)).await;
    let first = json!({"operations":[{"op":"reorder_node","id":"r24","index":4}]});
    let (fields, all) = p.changed("reorder", first).await;
    assert_eq!((all.len(), &fields["changedCount"]), (21, &json!(21)));
    assert_eq!(fields["collateralIds"], json!(names(4..24)));
    assert!(fields.get("collateralCount").is_none());
    // Copies are created by the batch; the siblings after them are not.
    let copy = json!({"operations":[{"op":"duplicate_subtree","id":"r00","prefix":"c-"}]});
    let (fields, all) = p.changed("copy", copy).await;
    assert!(all.contains(&"c-r00".to_owned()));
    assert_eq!(fields["changedCount"], 25);
    assert_eq!(fields["collateralCount"], 24);
    assert!(!fields["collateralIds"].to_string().contains("c-r00"));
}

#[tokio::test]
async fn a_node_named_only_as_a_parent_is_collateral() {
    let mut ops = frame(25);
    let group = json!({"op":"create_node","id":"b","kind":"group","parentId":"f","props":{}});
    ops.as_array_mut().unwrap().push(group);
    let p = Project::with(ops).await;
    // `b` only gets a child, which changes no row of its own; the insert before it does.
    let ops = json!({"operations":[rect("in", "b"),
        {"op":"create_node","id":"g","kind":"group","parentId":"f","index":0,"props":{}}]});
    let (fields, all) = p.changed("ops", ops).await;
    assert_eq!(all.len(), 28, "{all:?}");
    assert_eq!(fields["collateralCount"], 26, "{fields}");
    assert_eq!(fields["collateralIds"][0], "b");
}

#[tokio::test]
async fn source_ids_generated_or_written_are_created_and_masters_change_alone() {
    let p = Project::with(json!([
        {"op":"create_node","id":"p","kind":"page","parentId":null,"props":{}}
    ]))
    .await;
    let texts = "    text font=font_bundled size=12/16 \"T\"\n".repeat(24);
    let source = format!("@token ink #000\n@in p\n  comp#m 100x100 col\n{texts}  use#i m\n");
    let batch = json!({ "source": source });
    let result = p.send("apply_batch", "source", batch.clone()).await;
    assert_eq!(result["changedCount"], 27, "{result}");
    assert!(result.get("changedIds").is_none() && result.get("collateralIds").is_none());
    // The generated IDs are listed once, by line; the rest of the result stays short.
    let mut rest = result.clone();
    let ids = rest.as_object_mut().unwrap().remove("autoIds").unwrap();
    assert_eq!(ids.as_object().unwrap().len(), 24, "{ids}");
    let size = rest.to_string().len();
    assert!(size < 250, "{size} B: {result}");
    // The stored result a replay reads still has the whole list.
    let again = p.send("apply_batch", "source", batch).await;
    assert_eq!(
        (&again["replayed"], &again["changedCount"]),
        (&json!(true), &json!(27))
    );
    // Editing the master changes its rows; an instance has none of its own.
    let edit = json!({"operations":[{"op":"update_node","id":"m","props":{"width":120}}]});
    let (fields, _) = p.changed("edit", edit).await;
    assert_eq!(fields, json!({"changedIds":["m"]}));
}

#[tokio::test]
async fn files_and_page_guards_are_summarized_and_events_are_not() {
    let p = Project::with(frame(30)).await;
    let url = format!(
        "{}/api/v1/projects/{}/events?cursor={}:1",
        p.server.url, p.id, p.id
    );
    let response = p.server.client.get(url).send().await.unwrap();
    assert!(response.status().is_success(), "{}", response.status());
    let mut stream = response.bytes_stream();
    let inbox = p.server.root.path().join("test-project/inbox");
    let ops = json!([{"op":"update_node","id":"f","props":{"x":1}},
        {"op":"reorder_node","id":"r29","index":0}]);
    std::fs::write(inbox.join("move.json"), ops.to_string()).unwrap();
    let file = json!({"path":"move.json","expectedRevision":1,"strict":true,"pageIds":["p"]});
    let result = p.send("apply_batch_file", "file", file).await;
    assert_eq!(result["committedRevision"], 2, "{result}");
    assert_eq!(result["changedCount"], 31, "{result}");
    assert_eq!(result["collateralCount"], 29);
    assert_eq!(result["collateralIds"], json!(names(0..20)));
    assert_eq!(result["editGuard"]["pageIds"], json!(["p"]));
    let mut text = String::new();
    let read = async {
        while !(text.contains("\"revision\":2") && text.ends_with("\n\n")) {
            let chunk = stream.next().await.unwrap().unwrap();
            text.push_str(&String::from_utf8_lossy(&chunk));
        }
    };
    let waited = tokio::time::timeout(Duration::from_secs(5), read).await;
    assert!(waited.is_ok(), "{text}");
    let commit = text.lines().filter_map(|l| l.strip_prefix("data: "));
    let mut commit = commit.filter_map(|l| serde_json::from_str::<Value>(l).ok());
    let commit = commit.rfind(|e| e["revision"] == 2).unwrap();
    assert_eq!(
        commit["changedIds"].as_array().unwrap().len(),
        31,
        "{commit}"
    );
}
