//! On PostgreSQL a rejected batch tells the same failures as on SQLite (`batch_failures`).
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
