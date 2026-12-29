//! Actual compact JSON result bytes (excluding JSON-RPC/SSE) of a repeatable workflow, and the
//! budget of each document. A document that loads early is read again on every later model call,
//! so its size is what a session pays most for.
#[allow(dead_code)]
mod support;
use serde_json::{json, Value};
use support::Server;

/// Every published document with the most bytes its `resources/read` result may take, and
/// whether the workflow total counts it. The caps are never raised: a new sentence replaces an
/// old one, or goes to the document of its case.
const DOCUMENTS: &[(&str, usize, bool)] = &[
    ("skill://fagent/author-frame.md", 12_000, true),
    ("skill://fagent/implement-frame.md", 13_700, true),
    // Capped at 4 KiB of text by the compiler's tests; the total has never counted it.
    ("skill://fagent/ocd.md", 4_400, false),
    ("skill://fagent/json-operations.md", 3_700, true),
    ("skill://fagent/props.md", 9_000, true),
    // Read when a design has more than solid colors and plain shadows; no part of this workflow.
    ("skill://fagent/effects.md", 6_000, false),
    ("skill://fagent/shape.md", 4_000, false),
    ("skill://fagent/type.md", 3_000, false),
    ("skill://fagent/instances.md", 4_000, true),
    ("skill://fagent/animations.md", 4_000, true),
    ("skill://fagent/states.md", 4_000, true),
    ("fagent://capabilities", 7_000, true),
];

/// Bytes of the whole workflow: 87 018 plus 30 B of headroom. It was 104 970 under a cap of
/// 105 000 until Task 60 split the property reference, listed only the exceptions in
/// capabilities and removed what several documents repeated.
const TOTAL_MAX: usize = 87_048;

fn bytes(value: &Value) -> usize {
    serde_json::to_vec(value).unwrap().len()
}

#[tokio::test]
async fn measure_discovery_workflow() {
    let s = Server::start().await;
    let p = s.project().await;
    let result = s.batch(&p, 0, "fixture", support::design()).await;
    assert_eq!(result["committedRevision"], 1, "{result}");
    let tools = s.rpc("tools/list", json!({})).await;
    println!(
        "discovery-workflow: tools={} B; tools-array={} B (result wrapper excluded)",
        bytes(&tools),
        bytes(&tools["tools"])
    );
    let listed = s.rpc("resources/list", json!({})).await;
    println!("discovery-workflow: resources={} B", bytes(&listed));
    let mut total = bytes(&tools) + bytes(&listed);

    let mut uris: Vec<&str> = listed["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].as_str().unwrap())
        .collect();
    let mut known: Vec<&str> = DOCUMENTS.iter().map(|(uri, _, _)| *uri).collect();
    uris.sort_unstable();
    known.sort_unstable();
    assert_eq!(uris, known, "every listed document has a budget");
    let mut over = Vec::new();
    for (uri, max, counted) in DOCUMENTS {
        let size = bytes(&s.rpc("resources/read", json!({ "uri": uri })).await);
        println!("discovery-workflow: {uri}={size} B of {max}");
        if size > *max {
            over.push(format!("{uri} is {size} B > {max}"));
        }
        if *counted {
            total += size;
        }
    }
    let context = s
        .call(
            "get_design_context",
            json!({"projectId":p,"frameId":"frame","compact":true}),
        )
        .await;
    assert_eq!(context["nodes"].as_array().unwrap().len(), 2);
    let size = bytes(&context);
    total += size;
    println!("discovery-workflow: context={size} B; total={total} B");
    assert!(over.is_empty(), "{over:?}");
    assert!(total < TOTAL_MAX, "discovery workflow is {total} B");
}
