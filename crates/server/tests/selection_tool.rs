//! `get_selection` is there only for a host that has a selection to tell. `fagent-server` has
//! none: its `tools/list` keeps every byte, and the tool is as unknown as any other.
#[allow(dead_code)] // Most of it is unused here.
mod support;
use fagent_server::{
    embed::{Selection, ServerHandle},
    AppState, Config,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use support::Server;

/// The body of one sessionless request, as it came.
async fn post(url: &str, method: &str, mut params: Value) -> String {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {"name": "selection-tool", "version": "1"}
    });
    let mut request = reqwest::Client::new()
        .post(format!("{url}/mcp"))
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", method);
    if let Some(name) = params["name"].as_str() {
        request = request.header("mcp-name", name);
    }
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let text = request.json(&body).send().await.unwrap().text().await;
    let text = text.unwrap();
    let mut lines = text.lines().map(|line| line.trim_start_matches("data: "));
    let answer = lines.find(|line| line.starts_with('{'));
    answer.unwrap_or_else(|| panic!("{text}")).to_owned()
}

async fn call(url: &str, arguments: Value) -> Value {
    let params = json!({"name": "get_selection", "arguments": arguments});
    let answer: Value = serde_json::from_str(&post(url, "tools/call", params).await).unwrap();
    answer["result"]["structuredContent"].clone()
}

/// A server of its own over the storage of `s`, with what its host has selected.
async fn hosted(s: &Server, state: impl FnOnce(Config) -> AppState) -> (String, ServerHandle) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = (*s.state.config).clone();
    config.base_url = format!("http://{}", listener.local_addr().unwrap());
    let url = config.base_url.clone();
    (url, ServerHandle::serve(listener, state(config)))
}

#[tokio::test]
async fn the_tool_is_added_at_the_end_and_the_rest_of_the_list_keeps_its_bytes() {
    let s = Server::start().await;
    let provider = Arc::new(Selection::default);
    let state = |config| AppState::replacing(&s.state, config).with_selection(provider);
    let (url, _handle) = hosted(&s, state).await;
    let list = |url: String| async move { post(&url, "tools/list", json!({})).await };
    let (plain, hosted) = (list(s.url.clone()).await, list(url).await);
    assert!(!plain.contains("get_selection"));
    // Where the last tool of the catalog ends.
    let end = plain.rfind("}]").unwrap() + 1;
    let (before, after) = plain.split_at(end);
    let added = hosted.strip_prefix(before).expect("the same up to there");
    let added = added.strip_suffix(after).expect("the same from there on");
    let tool: Value = serde_json::from_str(added.strip_prefix(',').unwrap()).unwrap();
    assert_eq!(tool["name"], "get_selection");
    let none = json!({"type":"object","properties":{},"required":[],"additionalProperties":false});
    assert_eq!(tool["inputSchema"], none);
    assert_eq!(tool["annotations"]["readOnlyHint"], true);
    println!("get_selection: {} B", added.len());
}

#[tokio::test]
async fn it_answers_what_the_host_says_at_that_moment() {
    let s = Server::start().await;
    let selected = Arc::new(Mutex::new(Selection::default()));
    let seen = selected.clone();
    let provider = Arc::new(move || seen.lock().unwrap().clone());
    let state = AppState::replacing(&s.state, (*s.state.config).clone()).with_selection(provider);
    let (url, _handle) = hosted(&s, |_| state.clone()).await;
    let nothing = json!({"projectId":null,"projectName":null,"pageId":null,"frameId":null,
        "nodeId":null,"name":null,"revision":null});
    assert_eq!(call(&url, json!({})).await, nothing);
    *selected.lock().unwrap() = Selection {
        project_id: Some("p".into()),
        project_name: Some("Shop".into()),
        page_id: Some("home".into()),
        frame_id: Some("checkout".into()),
        node_id: Some("card/title".into()),
        name: Some("Title".into()),
        revision: Some(7),
    };
    let title = json!({"projectId":"p","projectName":"Shop","pageId":"home","frameId":"checkout",
        "nodeId":"card/title","name":"Title","revision":7});
    assert_eq!(call(&url, json!({})).await, title);
    let refused = call(&url, json!({"projectId":"p"})).await;
    assert_eq!(refused["error"]["code"], "INVALID_REQUEST", "{refused}");
    // Another port or `Config` is the same window still.
    let (next, _handle) = hosted(&s, |config| AppState::replacing(&state, config)).await;
    assert_eq!(call(&next, json!({})).await, title);
}

#[tokio::test]
async fn without_a_host_there_is_no_such_tool() {
    let s = Server::start().await;
    let answer = call(&s.url, json!({})).await;
    assert_eq!(answer["error"]["code"], "UNKNOWN_TOOL", "{answer}");
}
