use super::spaces::{collapsed, fit, scan, BUDGET_SHARE, ITEM, MAX_ITEMS, SUMMARY};
use fagent_storage::{Node, NodeKind};
use serde_json::{json, Value};

const BUDGET: usize = 65536;

fn node(id: &str, parent: Option<&str>, kind: NodeKind, props: Value) -> Node {
    Node {
        id: id.into(),
        parent_id: parent.map(Into::into),
        sort_key: 0,
        kind,
        props,
    }
}

fn tree(texts: &[&str]) -> Vec<Node> {
    let mut nodes = vec![
        node("page", None, NodeKind::Page, json!({})),
        node("frame", Some("page"), NodeKind::Frame, json!({})),
    ];
    for (i, text) in texts.iter().enumerate() {
        nodes.push(node(
            &format!("t{i}"),
            Some("frame"),
            NodeKind::Text,
            json!({"text": text}),
        ));
    }
    nodes
}

fn single(text: &str) -> Vec<Value> {
    collapsed(&tree(&[text]), "frame", BUDGET)
}

fn ids(issues: &[Value]) -> Vec<&str> {
    issues
        .iter()
        .filter(|d| d["code"] == ITEM)
        .map(|d| d["nodeId"].as_str().unwrap())
        .collect()
}

fn len(issues: &[Value]) -> usize {
    serde_json::to_vec(issues).unwrap().len()
}

#[test]
fn leading_and_trailing_collapsible_spaces_are_flagged() {
    let issues = single("   Abc");
    let summary = &issues[0];
    assert_eq!(summary["code"], SUMMARY);
    assert_eq!(summary["severity"], "info");
    assert_eq!(summary["frameId"], "frame");
    assert_eq!(
        summary["scope"],
        "full-effective-expanded-frame-before-pagination"
    );
    assert!(summary["message"].as_str().unwrap().contains("padding"));
    assert_eq!(summary["reportedNodes"], 1);
    assert_eq!(summary["omittedNodes"], 0);
    // Items carry only what differs per node.
    assert_eq!(
        issues[1],
        json!({"code":ITEM,"nodeId":"t0","edges":["leading"],"paragraphCount":1})
    );
    assert_eq!(single("Abc  ")[1]["edges"], json!(["trailing"]));
    let both = &single("Abc \n  Def")[1];
    assert_eq!(both["edges"], json!(["leading", "trailing"]));
    assert_eq!(both["paragraphCount"], 2);
    assert_eq!(single("\tAbc")[1]["edges"], json!(["leading"]));
    // The ASCII space before the NBSP still collapses.
    assert_eq!(single(" \u{a0}Abc")[1]["edges"], json!(["leading"]));
}

#[test]
fn kept_or_empty_edges_are_not_flagged() {
    for text in [
        "",
        "   ",
        "\n\n",
        "a\r\nb",
        "a\n   \nb",
        "a  b",
        "\u{a0}\u{a0}Abc",
        "\u{2003}Abc",
    ] {
        assert_eq!(single(text), Vec::<Value>::new(), "{text:?}");
    }
}

#[test]
fn hidden_and_out_of_frame_text_is_ignored() {
    let mut nodes = tree(&["  hidden"]);
    nodes[2].props["visible"] = json!(false);
    nodes.push(node(
        "group",
        Some("frame"),
        NodeKind::Group,
        json!({"visible": false}),
    ));
    nodes.push(node(
        "nested",
        Some("group"),
        NodeKind::Text,
        json!({"text":" nested"}),
    ));
    nodes.push(node("other", Some("page"), NodeKind::Frame, json!({})));
    nodes.push(node(
        "outside",
        Some("other"),
        NodeKind::Text,
        json!({"text":" outside"}),
    ));
    assert_eq!(collapsed(&nodes, "frame", BUDGET), Vec::<Value>::new());
    assert_eq!(ids(&collapsed(&nodes, "other", BUDGET)), ["outside"]);
    // A frame below a hidden ancestor renders nothing.
    nodes.push(node("inner", Some("group"), NodeKind::Frame, json!({})));
    nodes.push(node(
        "deep",
        Some("inner"),
        NodeKind::Text,
        json!({"text":" deep"}),
    ));
    assert_eq!(collapsed(&nodes, "inner", BUDGET), Vec::<Value>::new());
}

#[test]
fn items_are_capped_with_a_summary_and_never_echo_source_text() {
    let texts: Vec<String> = (0..11).map(|i| format!("  secret{i}")).collect();
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    let issues = collapsed(&tree(&refs), "frame", BUDGET);
    assert_eq!(issues.len(), 1 + MAX_ITEMS);
    assert_eq!(issues[0]["code"], SUMMARY);
    assert_eq!(issues[0]["reportedNodes"], 8);
    assert_eq!(issues[0]["omittedNodes"], 3);
    assert!(issues[1..].iter().all(|d| d["code"] == ITEM));
    assert!(!json!(issues).to_string().contains("secret"));
}

#[test]
fn authored_text_precedes_folded_instance_copies() {
    let mut nodes = tree(&[]);
    for i in 0..10 {
        let inst = format!("inst{i}");
        nodes.push(node(&inst, Some("frame"), NodeKind::Frame, json!({})));
        // inst9 overrides the master text with different text of its own.
        let text = if i == 9 { "  Own" } else { "  Abc" };
        nodes.push(node(
            &format!("{inst}/t1"),
            Some(&inst),
            NodeKind::Text,
            json!({ "text": text }),
        ));
    }
    nodes.push(node(
        "plain",
        Some("frame"),
        NodeKind::Text,
        json!({"text":"Abc "}),
    ));
    let issues = collapsed(&nodes, "frame", BUDGET);
    assert_eq!(ids(&issues), ["plain", "inst0/t1", "inst9/t1"]);
    assert_eq!(issues[2]["copies"], 8);
    assert!(issues[3].get("copies").is_none());
    // Node counts: plain, inst0/t1 with its 8 folded copies, inst9/t1.
    assert_eq!(issues[0]["reportedNodes"], 11);
    assert_eq!(issues[0]["omittedNodes"], 0);
}

#[test]
fn small_budgets_drop_items_then_the_message_then_keep_counts_only() {
    let texts: Vec<String> = (0..12).map(|i| format!("  label {i}")).collect();
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    let nodes = tree(&refs);
    let items = scan(&nodes, "frame");
    assert_eq!(items.len(), 12);
    let full = fit(items.clone(), "frame", usize::MAX);
    assert_eq!(full.len(), 1 + MAX_ITEMS);
    // Fewer items keep the full summary first.
    let fewer = fit(items.clone(), "frame", len(&full) - 1);
    assert_eq!(fewer.len(), MAX_ITEMS);
    assert!(fewer[0]["message"].is_string());
    assert_eq!(fewer[0]["omittedNodes"], 5);
    // A 2048-byte read keeps a few items without the message.
    let small = collapsed(&nodes, "frame", 2048);
    assert!(len(&small) <= 2048 / BUDGET_SHARE);
    assert!(small[0].get("message").is_none());
    assert!(!ids(&small).is_empty());
    // The minimum budget keeps the compact summary with counts only.
    let minimum = collapsed(&nodes, "frame", 1024);
    assert_eq!(
        minimum,
        [json!({"code":SUMMARY,"severity":"info","reportedNodes":0,"omittedNodes":12})]
    );
    assert!(len(&minimum) <= 1024 / BUDGET_SHARE);
    assert_eq!(fit(items, "frame", 0), minimum);
}

#[test]
fn siblings_are_scanned_in_sort_key_order_not_vector_order() {
    let mut nodes = tree(&[]);
    let keyed = [("late", 3), ("early", 1), ("group", 2)];
    for (id, key) in keyed {
        let (kind, props) = if id == "group" {
            (NodeKind::Frame, json!({}))
        } else {
            (NodeKind::Text, json!({"text":"  Abc"}))
        };
        let mut n = node(id, Some("frame"), kind, props);
        n.sort_key = key;
        nodes.push(n);
    }
    // The group's children are also stored out of sort_key order.
    for (id, key) in [("group_b", 5), ("group_a", 4)] {
        let mut n = node(id, Some("group"), NodeKind::Text, json!({"text":"Abc "}));
        n.sort_key = key;
        nodes.push(n);
    }
    let issues = collapsed(&nodes, "frame", BUDGET);
    assert_eq!(ids(&issues), ["early", "group_a", "group_b", "late"]);
}
