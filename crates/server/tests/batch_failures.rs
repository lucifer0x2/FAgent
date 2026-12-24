//! `otherErrors`: a rejected batch tells every failure that no other one causes, the same for
//! inline, file, dry-run and mixed batches, and writes nothing.
mod batch_failures_support;
#[allow(dead_code)]
mod support;
use batch_failures_support::{Call, Case};
use serde_json::{json, Value};
use support::Server;

impl Call for Server {
    async fn call(&self, name: &str, args: Value) -> Value {
        Server::call(self, name, args).await
    }
}

#[tokio::test]
async fn sqlite_tells_independent_failures_together() {
    let s = Server::start().await;
    let project = s.project().await;
    let inbox = s.root.path().join("test-project/inbox");
    let case = Case {
        client: &s,
        project,
        inbox: &inbox,
    };
    case.run().await;
}

#[tokio::test]
async fn a_single_failure_is_told_as_before_and_many_are_cut() {
    let s = Server::start().await;
    let p = s.project().await;
    let send = |source: String| {
        let args = json!({"projectId":p,"idempotencyKey":"k","source":source});
        s.call("apply_batch", args)
    };
    let one = send("page#p\n  rect#a colr=1\n".into()).await;
    assert_eq!(
        one["error"],
        json!({"code":"SOURCE_PARSE_FAILED","message":"Unknown key `colr`","retryable":false,
            "field":"source","line":2,"column":10})
    );
    // The same mistake on many lines is one entry with their places.
    let same = send(format!("page#p\n{}", "  rect colr=1\n".repeat(5))).await;
    let others = same["error"]["otherErrors"].as_array().unwrap();
    assert_eq!(others.len(), 1, "{same}");
    assert_eq!(
        (&others[0]["line"], &others[0]["alsoLines"]),
        (&json!(3), &json!([4, 5, 6]))
    );
    // Of the same mistake stored nodes would have, the first nine are looked at.
    let same = send(format!("page#p\n{}", "  group opacity=2\n".repeat(20))).await;
    let others = same["error"]["otherErrors"].as_array().unwrap();
    assert_eq!(others.len(), 1, "{same}");
    assert_eq!(others[0]["alsoLines"].as_array().unwrap().len(), 7);
    assert_eq!(same["error"]["moreErrors"], true);
    let ops: Vec<Value> = (0..20).map(|_| json!({"op":"delete_subtree"})).collect();
    let args = json!({"projectId":p,"idempotencyKey":"k","operations":ops});
    let same = s.call("apply_batch", args).await;
    assert_eq!(same["error"]["otherErrors"].as_array().unwrap().len(), 7);
    assert_eq!(same["error"]["moreErrors"], true);
    // Different ones stop at eight.
    let lines: String = (0..30).map(|i| format!("  rect#r{i} key{i}=1\n")).collect();
    let many = send(format!("page#p\n{lines}")).await;
    assert_eq!(many["error"]["otherErrors"].as_array().unwrap().len(), 7);
    assert_eq!(many["error"]["moreErrors"], true);
    let size = serde_json::to_vec(&many).unwrap().len();
    assert!(size < 2_048, "{size} B");
}

/// Overrides name what the whole batch leaves behind, so what a batch is cut off from cannot be
/// called missing.
#[tokio::test]
async fn an_override_is_judged_against_the_whole_batch() {
    let s = Server::start().await;
    let p = s.project().await;
    let base = "page#p\n  comp#m 10x10\n    rect#mr 5x5\n  frame#f 100x100\n";
    let send = |key: &str, source: String, operations: Value| {
        let mut args = json!({"projectId":p,"idempotencyKey":key,"source":source});
        if operations.is_array() {
            args["operations"] = operations;
        }
        s.call("apply_batch", args)
    };
    let base = send("base", base.into(), Value::Null).await;
    assert_eq!(base["committedRevision"], 1, "{base}");
    let uses = "@in f\n  group#g\n    use#i m mr.fill=$later\n";
    let rects = "    rect 1x1\n".repeat(498);
    // More than 500 operations: the token is created by a line that was not read.
    let extra = "    rect 1x1\n@token later #fff\n";
    let error = send("k", format!("{uses}{rects}{extra}"), Value::Null).await;
    let message = error["error"]["message"].as_str().unwrap();
    assert!(message.contains("more than 500 operations"), "{error}");
    assert!(!error.to_string().contains("later"), "{error}");
    // A wrong line beside JSON operations that go over the limit together.
    let token = json!([{"op":"upsert_token",
        "token":{"id":"later","name":"Later","type":"color","value":"#fff"}}]);
    let error = send(
        "k",
        format!("{uses}{rects}    rect colr=1\n"),
        token.clone(),
    )
    .await;
    assert_eq!(error["error"]["message"], "Unknown key `colr`", "{error}");
    assert!(!error.to_string().contains("later"), "{error}");
    // Within the limit both the wrong opacity and what nothing creates are told.
    let wrong = "@in f\n  use#i m opacity=2 mr.fill=$later\n  use#j m mr.fill=$never\n";
    let error = send("k", wrong.into(), token).await;
    assert_eq!(error["error"]["field"], "opacity", "{error}");
    let others = error["error"]["otherErrors"].as_array().unwrap();
    assert_eq!(others.len(), 1, "{error}");
    assert_eq!(
        (&others[0]["line"], &others[0]["nodeId"]),
        (&json!(3), &json!("j"))
    );
}
