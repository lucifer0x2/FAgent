//! `read_guide` returns the published resources, and nothing else, to clients whose agents
//! cannot call `resources/read`.
#[allow(dead_code)]
mod support;
use serde_json::{json, Value};
use support::Server;

#[tokio::test]
async fn every_resource_reads_the_same_through_the_tool() {
    let s = Server::start().await;
    let listed = s.rpc("resources/list", json!({})).await;
    let listed = listed["resources"].as_array().unwrap();
    assert!(!listed.is_empty());
    for resource in listed {
        let uri = &resource["uri"];
        let read = s.rpc("resources/read", json!({ "uri": uri })).await;
        let content = &read["contents"][0];
        let guide = s.call("read_guide", json!({ "uri": uri })).await;
        assert_eq!(
            guide,
            json!({"uri":uri,"mimeType":content["mimeType"],"text":content["text"]})
        );
        assert_eq!(guide["mimeType"], resource["mimeType"]);
        assert_eq!(guide["text"].as_str().unwrap().len(), resource["size"]);
    }
}

#[tokio::test]
async fn any_other_uri_fails_with_the_list() {
    let s = Server::start().await;
    let listed = s.rpc("resources/list", json!({})).await;
    let uris: Vec<Value> = listed["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].clone())
        .collect();
    let missing = "skill://fagent/missing.md";
    for (uri, meant) in [
        (missing, None),
        ("", None),
        ("file:///etc/hosts", None),
        ("skill://fagent/../ocd.md", Some("skill://fagent/ocd.md")),
        ("ocd.md", Some("skill://fagent/ocd.md")),
        ("props", Some("skill://fagent/props.md")),
        ("skill://fagent/prop.md", Some("skill://fagent/props.md")),
        ("skill://fagent/ocd", Some("skill://fagent/ocd.md")),
    ] {
        let failed = s.call("read_guide", json!({ "uri": uri })).await;
        let error = &failed["error"];
        assert_eq!(error["code"], "GUIDE_NOT_FOUND", "{uri}: {failed}");
        assert_eq!(error["field"], "uri");
        assert_eq!(error["uris"], json!(uris));
        assert_eq!(error["suggestion"].as_str(), meant, "{uri}");
    }
    for args in [
        json!({}),
        json!({"uri":7}),
        json!({"uri":missing,"path":"x"}),
    ] {
        let failed = s.call("read_guide", args).await;
        assert_eq!(failed["error"]["code"], "INVALID_REQUEST", "{failed}");
    }
}

#[tokio::test]
async fn the_tool_is_declared_read_only_and_idempotent() {
    let s = Server::start().await;
    let tools = s.rpc("tools/list", json!({})).await;
    let tools = tools["tools"].as_array().unwrap();
    let guide = tools.iter().find(|t| t["name"] == "read_guide").unwrap();
    assert_eq!(
        guide["annotations"],
        json!({"readOnlyHint":true,"idempotentHint":true})
    );
}
