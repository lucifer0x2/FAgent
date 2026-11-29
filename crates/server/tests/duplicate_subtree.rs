//! `duplicate_subtree` through `apply_batch`: the JSON operation and OCD `@dup`, the
//! `idMap` result on commit, dry run and replay, schema rejection of a bad prefix and
//! reads of the copy.
#[allow(dead_code)]
mod support;
use serde_json::{json, Value};
use support::Server;

fn ids(nodes: &Value) -> Vec<String> {
    let nodes = nodes.as_array().unwrap().iter();
    nodes
        .map(|n| n["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn a_copy_reports_its_id_map_on_dry_run_commit_and_replay() {
    let s = Server::start().await;
    let p = s.project().await;
    let source = "page#home\n  frame#screen 400x300 col\n    frame#card 200x100 col\n      rect#icon 20x20\n    rect#after 10x10\n@note card \"Card note\" id=n_card\n";
    let created = s
        .call(
            "apply_batch",
            json!({"projectId":p,"expectedRevision":0,"idempotencyKey":"seed","source":source}),
        )
        .await;
    assert_eq!(created["committedRevision"], 1, "{created}");
    assert!(created.get("idMap").is_none(), "{created}");
    let copy = |dry: bool| {
        json!({"projectId":p,"expectedRevision":1,"idempotencyKey":"dup","dryRun":dry,
            "operations":[{"op":"duplicate_subtree","id":"card","prefix":"v2-"}]})
    };
    let id_map = json!({"0":{"card":"v2-card","icon":"v2-icon"}});
    let preview = s.call("apply_batch", copy(true)).await;
    assert_eq!(preview["dryRun"], true, "{preview}");
    assert_eq!(preview["idMap"], id_map, "{preview}");
    let committed = s.call("apply_batch", copy(false)).await;
    assert_eq!(committed["committedRevision"], 2, "{committed}");
    assert_eq!(committed["idMap"], id_map, "{committed}");
    let changed = committed["changedIds"].as_array().unwrap();
    for id in ["v2-card", "v2-icon", "after"] {
        assert!(changed.contains(&json!(id)), "{id}: {committed}");
    }
    let replay = s.call("apply_batch", copy(false)).await;
    assert_eq!(replay["replayed"], true, "{replay}");
    assert_eq!(replay["idMap"], id_map, "{replay}");
    let subtree = s
        .call("get_subtree", json!({"projectId":p,"nodeId":"v2-card"}))
        .await;
    assert_eq!(ids(&subtree["nodes"]), ["v2-card", "v2-icon"], "{subtree}");
    let outline = s
        .call(
            "get_subtree",
            json!({"projectId":p,"nodeId":"screen","depth":1}),
        )
        .await;
    let children: Vec<String> = ids(&outline["nodes"]).into_iter().skip(1).collect();
    assert_eq!(children, ["card", "v2-card", "after"], "{outline}");
}

#[tokio::test]
async fn ocd_dup_compiles_to_the_operation_and_errors_name_the_operation() {
    let s = Server::start().await;
    let p = s.project().await;
    let source =
        "page#home\n  frame#row 400x100 row\n    frame#card 100x100\n  frame#other 400x100 row\n";
    let seed = json!({"projectId":p,"expectedRevision":0,"idempotencyKey":"seed","source":source});
    assert_eq!(s.call("apply_batch", seed).await["committedRevision"], 1);
    let dup = json!({"projectId":p,"expectedRevision":1,"idempotencyKey":"dup",
        "source":"@dup card a- other\n@dup card b- other 0\n"});
    let result = s.call("apply_batch", dup).await;
    assert_eq!(result["committedRevision"], 2, "{result}");
    assert_eq!(
        result["idMap"],
        json!({"0":{"card":"a-card"},"1":{"card":"b-card"}})
    );
    let other = s
        .call(
            "get_subtree",
            json!({"projectId":p,"nodeId":"other","depth":1}),
        )
        .await;
    let children: Vec<String> = ids(&other["nodes"]).into_iter().skip(1).collect();
    assert_eq!(children, ["b-card", "a-card"], "{other}");
    // The schema rejects a bad prefix before storage; storage reports a taken copy id.
    let bad = json!({"projectId":p,"expectedRevision":2,"idempotencyKey":"bad",
        "operations":[{"op":"duplicate_subtree","id":"card","prefix":"a b"}]});
    let error = &s.call("apply_batch", bad).await["error"];
    assert_eq!(error["code"], "INVALID_REQUEST", "{error}");
    assert_eq!(error["field"], "operations[0].prefix", "{error}");
    let card = json!({"projectId":p,"nodeId":"card","depth":0});
    let before = s.call("get_subtree", card.clone()).await;
    let taken = json!({"projectId":p,"expectedRevision":2,"idempotencyKey":"taken",
        "operations":[{"op":"update_node","id":"card","props":{"name":"Card"}},
            {"op":"duplicate_subtree","id":"card","prefix":"a-"}]});
    let error = &s.call("apply_batch", taken).await["error"];
    assert_eq!(error["code"], "VALIDATION_FAILED", "{error}");
    assert_eq!(error["field"], "prefix", "{error}");
    assert_eq!(error["opIndex"], 1, "{error}");
    // The failed batch rolled back its earlier update: `card` reads the same and
    // revision 2 is still current.
    assert_eq!(s.call("get_subtree", card).await, before);
    let retry = json!({"projectId":p,"expectedRevision":2,"idempotencyKey":"retry",
        "strict":true,"operations":[{"op":"duplicate_subtree","id":"card","prefix":"c-"}]});
    let result = s.call("apply_batch", retry).await;
    assert_eq!(result["committedRevision"], 3, "{result}");
    assert_eq!(result["idMap"], json!({"0":{"card":"c-card"}}));
}
