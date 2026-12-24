//! On PostgreSQL a rejected batch tells the same failures as on SQLite (`batch_failures`), and
//! a large one is summarized the same (`batch_results`).
mod batch_failures_support;
#[allow(dead_code)] // Only `start_with_inbox` and `call` are used here.
mod postgres_backend_support;
use batch_failures_support::{Call, Case};
use postgres_backend_support::Server;
use serde_json::{json, Value};

impl Call for Server {
    async fn call(&self, name: &str, args: Value) -> Value {
        Server::call(self, name, args).await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
async fn postgres_tells_independent_failures_together() {
    let root = tempfile::tempdir().unwrap();
    let server = Server::start_with_inbox(Some(root.path().into())).await;
    let slug = format!("failures-pg-{}", uuid::Uuid::new_v4().simple());
    let created = json!({"slug":slug,"name":"Failures"});
    let created = server.call("create_project", created).await;
    let inbox = root.path().join(&slug).join("inbox");
    let case = Case {
        client: &server,
        project: created["projectId"].as_str().unwrap().to_owned(),
        inbox: &inbox,
    };
    case.run().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
async fn postgres_summarizes_a_large_batch_and_its_replay() {
    let server = Server::start().await;
    let slug = format!("results-pg-{}", uuid::Uuid::new_v4().simple());
    let created = json!({"slug":slug,"name":"Results"});
    let created = server.call("create_project", created).await;
    let project = created["projectId"].clone();
    let send = |key: &str, source: String, dry: bool| {
        let args = json!({"projectId":project,"idempotencyKey":key,"source":source,"dryRun":dry});
        server.call("apply_batch", args)
    };
    let rects: String = (0..30).map(|i| format!("    rect#r{i:02} 1x1\n")).collect();
    let made = format!("page#p\n  frame#f 9x9\n{rects}  group#z\n");
    let made = send("make", made, false).await;
    assert_eq!(made["changedCount"], 33, "{made}");
    assert!(made.get("collateralIds").is_none());
    // The frame goes, and a token takes the ID of one of its nodes.
    let drop = "@del f\n@token r07 #000\n";
    let dry = send("drop", drop.into(), true).await;
    let done = send("drop", drop.into(), false).await;
    // What happens to the project later does not change the answer.
    let later = send("later", "@del z".into(), false).await;
    assert_eq!(later["committedRevision"], 3, "{later}");
    let again = send("drop", drop.into(), false).await;
    assert_eq!(again["replayed"], true, "{again}");
    let listed: Vec<String> = (0..20).map(|i| format!("r{i:02}")).collect();
    for result in [&dry, &done, &again] {
        assert_eq!(result["changedCount"], 31, "{result}");
        assert_eq!(result["collateralIds"], json!(listed), "{result}");
        assert_eq!(result["collateralCount"], 30);
    }
    let changes = json!({"projectId":project,"sinceRevision":1});
    let changes = server.call("get_changes", changes).await;
    let all = changes["commits"][0]["changedIds"].as_array().unwrap();
    assert_eq!(all.len(), 31);
}
