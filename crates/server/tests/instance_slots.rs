//! Task 59 (FB-24): instance slots end to end on the native compute path: the scene
//! places slot content under `<inst>/<slotId>`, authored reads list it under the
//! instance, reference reads keep `childCount` to virtual nodes, find reports the placed
//! parent, the virtual slot node is read-only and a deleted instance takes its content.
#[allow(dead_code)]
mod native_support;
use native_support::Server;
use serde_json::{json, Value};

fn op(id: &str, kind: &str, parent: &str, props: Value) -> Value {
    let parent = (!parent.is_empty()).then_some(parent);
    json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props})
}

fn text(id: &str, parent: &str, props: Value) -> Value {
    let mut props = props;
    for (key, value) in [
        ("fontId", json!("font_bundled")),
        ("fontSize", json!(14)),
        ("lineHeight", json!(20)),
    ] {
        props[key] = value;
    }
    op(id, "text", parent, props)
}

/// A `Dialog` master (head, `body` and `foot` slots) and instance `d` in a 400×300
/// column root frame, filling both slots.
fn design() -> Value {
    json!([
        op("page", "page", "", json!({})),
        op(
            "frame",
            "frame",
            "page",
            json!({"width":400,"height":300,"layout":{"mode":"column"}})
        ),
        op(
            "dlg",
            "frame",
            "page",
            json!({"component":{"name":"Dialog"},"x":500,"width":240,
            "layout":{"mode":"column","padding":10,"gap":4}})
        ),
        op(
            "head",
            "rectangle",
            "dlg",
            json!({"width":"fill","height":20})
        ),
        op(
            "body",
            "frame",
            "dlg",
            json!({"slot":true,"width":"fill",
            "layout":{"mode":"column","gap":2}})
        ),
        op(
            "foot",
            "frame",
            "dlg",
            json!({"slot":true,"width":"fill","height":24,
            "layout":{"mode":"row","justify":"end"}})
        ),
        op(
            "d",
            "instance",
            "frame",
            json!({"componentId":"dlg",
            "overrides":{"body":{"layout":{"padding":6}}}})
        ),
        text(
            "msg",
            "d",
            json!({"slotId":"body","text":"Hello slot","width":"fill"})
        ),
        op(
            "ok",
            "rectangle",
            "d",
            json!({"slotId":"foot","width":40,"height":24})
        ),
    ])
}

async fn fixture(s: &Server) -> String {
    let p = s.project().await;
    let result = s.batch(&p, 0, design()).await;
    assert_eq!(result["committedRevision"], 1, "{result}");
    p
}

fn find<'a>(nodes: &'a Value, id: &str) -> &'a Value {
    let nodes = nodes.as_array().unwrap();
    nodes
        .iter()
        .find(|n| n["id"] == id)
        .unwrap_or_else(|| panic!("no node {id}"))
}

fn bounds(node: &Value) -> [f64; 4] {
    ["x", "y", "width", "height"].map(|k| node["bounds"][k].as_f64().unwrap())
}

#[tokio::test]
async fn slot_content_is_placed_in_the_scene() {
    let s = Server::start().await;
    let p = fixture(&s).await;
    let args = json!({"projectId":p,"revision":1,"frameId":"frame",
        "viewport":{"width":400,"height":300}});
    let pending = s.call("render_frame", args).await;
    let job = s.wait(pending["jobId"].as_str().unwrap()).await;
    assert_eq!(job["status"], "ready", "{job}");
    let nodes = &job["scene"]["nodes"];
    assert_eq!(find(nodes, "msg")["parentId"], "d/body");
    assert_eq!(find(nodes, "ok")["parentId"], "d/foot");
    // body = 240 − 2×10 wide below the 20 px head and the gap; padding 6 from the override.
    let body = bounds(find(nodes, "d/body"));
    assert_eq!(body, [10., 34., 220., 32.]);
    assert_eq!(bounds(find(nodes, "msg")), [16., 40., 208., 20.]);
    // The foot row ends with `ok`.
    let foot = bounds(find(nodes, "d/foot"));
    assert_eq!(bounds(find(nodes, "ok"))[0], foot[0] + foot[2] - 40.);
}

#[tokio::test]
async fn authored_reference_expand_and_find_reads() {
    let s = Server::start().await;
    let p = fixture(&s).await;
    let outline = s
        .call("get_outline", json!({"projectId":p,"nodeId":"frame"}))
        .await;
    let nodes = &outline["nodes"];
    assert_eq!(find(nodes, "msg")["parentId"], "d", "{outline}");
    // childCount counts the instance's virtual nodes (head, body, foot), not slot content.
    assert_eq!(find(nodes, "d")["childCount"], 3);
    let subtree = s
        .call("get_subtree", json!({"projectId":p,"nodeId":"d"}))
        .await;
    assert_eq!(find(&subtree["nodes"], "ok")["props"]["slotId"], "foot");

    let context = json!({"projectId":p,"frameId":"frame","limit":200});
    let reference = s.call("get_design_context", context.clone()).await;
    assert_eq!(find(&reference["nodes"], "msg")["parentId"], "d");
    assert_eq!(find(&reference["nodes"], "d")["childCount"], 3);
    let mut expand = context;
    expand["instances"] = json!("expand");
    let expanded = s.call("get_design_context", expand).await;
    assert_eq!(find(&expanded["nodes"], "msg")["parentId"], "d/body");

    let found = s
        .call("find_nodes", json!({"projectId":p,"textContains":"hello"}))
        .await;
    let matches = found["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 1, "{found}");
    assert_eq!(matches[0]["id"], "msg");
    assert_eq!(matches[0]["parentId"], "d/body");
    assert!(found.get("skippedInstanceMatches").is_none(), "{found}");
    let scoped = s
        .call(
            "find_nodes",
            json!({"projectId":p,"nodeId":"msg","kinds":["text"]}),
        )
        .await;
    assert_eq!(scoped["matches"][0]["parentId"], "d/body", "{scoped}");
    // An instance inside slot content counts its own virtual nodes only.
    let nested = json!({"componentId":"dlg","slotId":"foot"});
    let added = s
        .batch(&p, 1, json!([op("inner", "instance", "d", nested)]))
        .await;
    assert_eq!(added["committedRevision"], 2, "{added}");
    let outline = s
        .call("get_outline", json!({"projectId":p,"nodeId":"frame"}))
        .await;
    assert_eq!(
        find(&outline["nodes"], "inner")["childCount"],
        3,
        "{outline}"
    );
    assert_eq!(find(&outline["nodes"], "d")["childCount"], 3, "{outline}");
}

#[tokio::test]
async fn the_slot_node_is_read_only_and_deletes_cascade() {
    let s = Server::start().await;
    let p = fixture(&s).await;
    let rejected = s
        .batch(&p, 1, json!([op("x", "rectangle", "d/body", json!({}))]))
        .await;
    let error = &rejected["error"];
    assert_eq!(error["code"], "INSTANCE_CHILD_READONLY", "{rejected}");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("create_node parentId d with props.slotId"),
        "{message}"
    );
    let missing = s
        .batch(
            &p,
            1,
            json!([op("x", "rectangle", "d", json!({"width":4,"height":4}))]),
        )
        .await;
    assert_eq!(missing["error"]["field"], "props.slotId", "{missing}");
    let noted = s
        .batch(
            &p,
            1,
            json!([{"op":"create_note","id":"n1","nodeId":"msg","text":"Copy"}]),
        )
        .await;
    assert_eq!(noted["committedRevision"], 2, "{noted}");
    let deleted = s
        .batch(&p, 2, json!([{"op":"delete_subtree","id":"d"}]))
        .await;
    assert_eq!(deleted["committedRevision"], 3, "{deleted}");
    assert_eq!(deleted["deletedNoteIds"], json!(["n1"]), "{deleted}");
    let outline = s
        .call("get_outline", json!({"projectId":p,"nodeId":"frame"}))
        .await;
    let ids: Vec<&str> = (outline["nodes"].as_array().unwrap().iter())
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["frame"]);
}
