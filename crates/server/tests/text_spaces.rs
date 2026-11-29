//! FB-34: leading/trailing spaces collapse when text is measured; get_design_context
//! reports `TEXT_SPACE_COLLAPSED` for authored and instance-override text alike.
#[allow(dead_code)]
mod storage_backend_support;
#[allow(dead_code)]
mod support;
use serde_json::{json, Value};
use std::sync::Arc;
use storage_backend_support::memory::MemoryBackend;

const SUMMARY: &str = "TEXT_SPACE_COLLAPSED_SUMMARY";

fn collapsed(value: &Value) -> Vec<&Value> {
    value["diagnostics"]
        .as_array()
        .unwrap_or_else(|| panic!("{value}"))
        .iter()
        .filter(|d| d["code"] == "TEXT_SPACE_COLLAPSED")
        .collect()
}

fn summary(value: &Value) -> &Value {
    let mut found = value["diagnostics"]
        .as_array()
        .unwrap_or_else(|| panic!("{value}"))
        .iter()
        .filter(|d| d["code"] == SUMMARY);
    let first = found.next().unwrap_or_else(|| panic!("{value}"));
    assert!(found.next().is_none(), "{value}");
    first
}

fn ids<'a>(issues: &[&'a Value]) -> Vec<&'a str> {
    issues
        .iter()
        .map(|d| d["nodeId"].as_str().unwrap())
        .collect()
}

fn text(id: &str, parent: &str, text: &str) -> Value {
    json!({"op":"create_node","id":id,"kind":"text","parentId":parent,
        "props":{"text":text,"width":120,"height":24,"fontId":"font_bundled","fontSize":16,"lineHeight":20}})
}

fn instance(id: &str, master: &str, overrides: Value) -> Value {
    json!({"op":"create_node","id":id,"kind":"instance","parentId":"frame",
        "props":{"componentId":master,"overrides":overrides}})
}

/// Authored text, leading/trailing/mixed overrides, and one master text that many
/// instances copy, placed before an authored text that must still be named.
fn design() -> Value {
    let mut ops = vec![
        json!({"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}}),
        json!({"op":"create_node","id":"frame","kind":"frame","parentId":"page","props":{"width":400,"height":400}}),
        json!({"op":"create_node","id":"master","kind":"frame","parentId":"page","props":{"width":200,"height":40,"component":{"name":"Label"}}}),
        text("t1", "master", "Abc"),
        json!({"op":"create_node","id":"badge","kind":"frame","parentId":"page","props":{"width":200,"height":40,"component":{"name":"Badge"}}}),
        text("b1", "badge", "  New"),
        text("plain", "frame", "   Abc"),
        text("clean", "frame", "Abc def"),
        instance("inst", "master", json!({"t1":{"text":"  Abc"}})),
        instance("trail", "master", json!({"t1":{"text":"Abc  "}})),
        instance("mixed", "master", json!({"t1":{"text":"  Abc\nDef\t"}})),
        instance("same", "master", json!({})),
    ];
    for i in 0..9 {
        ops.push(instance(&format!("copy{i}"), "badge", json!({})));
    }
    ops.push(text("late", "frame", "Abc "));
    ops.push(json!({"op":"create_node","id":"dense","kind":"frame","parentId":"page","props":{"width":400,"height":400}}));
    for i in 0..10 {
        ops.push(text(&format!("label{i}"), "dense", "  Label"));
    }
    Value::Array(ops)
}

fn args(project: &str, frame: &str) -> Value {
    json!({"projectId":project,"frameId":frame,"properties":["name"],"limit":1,"notes":"none"})
}

fn assert_frame_report(first: &Value) {
    let issues = collapsed(first);
    // Authored text first, then one item per distinct instance copy.
    assert_eq!(
        ids(&issues),
        ["plain", "late", "inst/t1", "trail/t1", "mixed/t1", "copy0/b1"],
        "{first}"
    );
    let edges: Vec<&Value> = issues.iter().map(|d| &d["edges"]).collect();
    assert_eq!(edges[2], &json!(["leading"]));
    assert_eq!(edges[3], &json!(["trailing"]));
    assert_eq!(edges[4], &json!(["leading", "trailing"]));
    assert_eq!(issues[4]["paragraphCount"], 2);
    assert_eq!(issues[5]["copies"], 8);
    let head = summary(first);
    assert_eq!(head["severity"], "info");
    assert_eq!(head["frameId"], "frame");
    // Nodes, not items: copy0/b1 stands for itself and its 8 folded copies.
    assert_eq!(head["reportedNodes"], 14);
    assert_eq!(head["omittedNodes"], 0);
    assert!(head["message"].as_str().unwrap().contains("padding"));
    for d in issues.iter().copied().chain([head]) {
        assert!(!d.to_string().contains("Abc"), "{d}");
        assert!(!d.to_string().contains("New"), "{d}");
    }
}

#[tokio::test]
async fn spaces_are_reported_for_frame_text_and_instance_overrides() {
    let s = support::Server::start().await;
    let p = s.project().await;
    let result = s.batch(&p, 0, "spaces", design()).await;
    assert_eq!(result["committedRevision"], 1, "{result}");
    let args = args(&p, "frame");
    let first = s.call("get_design_context", args.clone()).await;
    assert_frame_report(&first);
    // The scan covers the whole frame before paging and instance expansion.
    let mut next = args.clone();
    next["cursor"] = first["nextCursor"].clone();
    assert!(next["cursor"].is_string(), "{first}");
    let page = s.call("get_design_context", next).await;
    assert_eq!(page["diagnostics"], first["diagnostics"]);
    let mut expanded = args;
    expanded["instances"] = json!("expand");
    expanded["depth"] = json!(0);
    let expanded = s.call("get_design_context", expanded).await;
    assert_eq!(expanded["diagnostics"], first["diagnostics"]);
}

#[tokio::test]
async fn small_budgets_compact_the_advisory_instead_of_failing_the_read() {
    let s = support::Server::start().await;
    let p = s.project().await;
    let result = s.batch(&p, 0, "spaces", design()).await;
    assert_eq!(result["committedRevision"], 1, "{result}");
    for budget in [1024, 2048] {
        let mut args = args(&p, "dense");
        args["budget"] = json!(budget);
        let read = s.call("get_design_context", args.clone()).await;
        assert!(read.get("error").is_none(), "{budget}: {read}");
        let head = summary(&read);
        let reported = head["reportedNodes"].as_u64().unwrap();
        assert_eq!(reported + head["omittedNodes"].as_u64().unwrap(), 10);
        assert_eq!(collapsed(&read).len() as u64, reported);
        // Every page carries the same fitted advisory, and the cursor still advances.
        args["cursor"] = read["nextCursor"].clone();
        assert!(args["cursor"].is_string(), "{read}");
        let page = s.call("get_design_context", args).await;
        assert_eq!(page["diagnostics"], read["diagnostics"], "{budget}");
    }
    let mut args = args(&p, "dense");
    args["budget"] = json!(1024);
    let minimum = s.call("get_design_context", args).await;
    assert_eq!(
        summary(&minimum),
        &json!({"code":SUMMARY,"severity":"info","reportedNodes":0,"omittedNodes":10})
    );
}

/// A custom backend has no authoritative read index, so context reads take the legacy
/// full-snapshot path (`tree_legacy.rs`); it must report what the scoped path reports.
#[tokio::test]
async fn custom_backend_legacy_read_reports_the_same_advisory() {
    let builtin = support::Server::start().await;
    let p = builtin.project().await;
    let result = builtin.batch(&p, 0, "spaces", design()).await;
    assert_eq!(result["committedRevision"], 1, "{result}");
    let scoped = builtin.call("get_design_context", args(&p, "frame")).await;
    let snapshot = builtin.get(&format!("/api/v1/projects/{p}/snapshot")).await;
    let mut nodes: Vec<fagent_storage::Node> =
        serde_json::from_value(snapshot["nodes"].clone()).unwrap();
    // The fixture backend serves only its own font.
    for node in nodes.iter_mut().filter(|n| n.props.get("fontId").is_some()) {
        node.props["fontId"] = json!("memory_font");
    }
    let backend = Arc::new(MemoryBackend::default());
    let s = storage_backend_support::Server::start(backend.clone()).await;
    let id = s
        .call("create_project", json!({"slug":"spaces","name":"Spaces"}))
        .await["projectId"]
        .as_str()
        .unwrap()
        .to_owned();
    backend.seed(&id, nodes);
    let legacy = s.call("get_design_context", args(&id, "frame")).await;
    assert_frame_report(&legacy);
    assert_eq!(legacy["diagnostics"], scoped["diagnostics"]);
}
