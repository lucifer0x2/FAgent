//! Per-node `responsive` entries through MCP reads and renders (Task 58).
#[allow(dead_code)]
mod multi_support;
#[allow(dead_code)]
mod support;
use multi_support::settled;
use serde_json::{json, Value};
use support::Server;

fn fixture() -> Value {
    json!([
        {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
        {"op":"create_node","id":"frame","kind":"frame","parentId":"page","props":{
            "width":1200,"height":400
        }},
        {"op":"create_node","id":"hero","kind":"rectangle","parentId":"frame","props":{
            "x":40,"y":30,"width":600,"height":80,"fill":"#336699",
            "responsive":[{"maxWidth":600,"props":{"x":0,"width":390}}]
        }},
        {"op":"create_node","id":"aside","kind":"rectangle","parentId":"frame","props":{
            "x":700,"y":30,"width":100,"height":40,"fill":"#225588",
            "responsive":[{"maxWidth":600,"props":{"visible":false}}]
        }}
    ])
}

fn node<'a>(response: &'a Value, id: &str) -> &'a Value {
    let nodes = response["nodes"].as_array().unwrap();
    nodes.iter().find(|node| node["id"] == id).unwrap()
}

#[tokio::test]
async fn viewport_reads_show_the_entry_and_renders_keep_the_revision() {
    let s = Server::start().await;
    let p = s.project().await;
    let result = s.batch(&p, 0, "responsive", fixture()).await;
    assert_eq!(result["committedRevision"], 1, "{result}");
    let authored = s
        .call(
            "get_design_context",
            json!({"projectId":p,"frameId":"frame"}),
        )
        .await;
    // A free frame whose children carry responsive entries has reflow information.
    assert_eq!(authored["diagnostics"], json!([]), "{authored}");

    let viewports = json!([{"width":390,"height":400},{"width":1200,"height":400}]);
    let context = settled(
        &s,
        json!({"projectId":p,"frameId":"frame","viewports":viewports}),
    )
    .await;
    assert_eq!(context["computed"]["status"], "ready", "{context}");
    assert_eq!(context["reflow"], true);
    let hero = &node(&context, "hero")["computedBounds"];
    assert_eq!(hero[0], json!({"x":0,"y":30,"width":390,"height":80}));
    assert_eq!(hero[1], json!({"x":40,"y":30,"width":600,"height":80}));
    let aside = &node(&context, "aside")["computedBounds"];
    assert_eq!(aside[0]["hidden"], true, "{aside}");
    assert!(aside[1].get("hidden").is_none(), "{aside}");
    assert_eq!(aside[1]["width"], 100);

    let jobs = context["computed"]["viewports"].as_array().unwrap();
    let rendered = s
        .call(
            "render_frame",
            json!({"projectId":p,"jobId":jobs[0]["jobId"],"waitMs":10000}),
        )
        .await;
    assert_eq!(rendered["status"], "ready", "{rendered}");
    assert_eq!(rendered["sceneKey"], jobs[0]["sceneKey"]);
    let after = s
        .call(
            "get_design_context",
            json!({"projectId":p,"frameId":"frame"}),
        )
        .await;
    assert_eq!(after["revision"], 1, "{after}");
}

/// The scope root's own list does not move it at render, so it is no reflow information.
#[tokio::test]
async fn a_list_on_the_scope_root_keeps_no_reflow_information() {
    let s = Server::start().await;
    let p = s.project().await;
    let ops = json!([
        {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
        {"op":"create_node","id":"tile","kind":"frame","parentId":"page","props":{
            "component":{"name":"Tile"},"width":200,"height":100,
            "responsive":[{"maxWidth":600,"props":{"width":120}}]
        }},
        {"op":"create_node","id":"dot","kind":"rectangle","parentId":"tile","props":{
            "x":10,"y":10,"width":20,"height":20
        }}
    ]);
    assert_eq!(s.batch(&p, 0, "tile", ops).await["committedRevision"], 1);
    let context = s
        .call(
            "get_design_context",
            json!({"projectId":p,"frameId":"tile"}),
        )
        .await;
    assert_eq!(
        context["diagnostics"][0]["code"], "NO_REFLOW_INFORMATION",
        "{context}"
    );
}
