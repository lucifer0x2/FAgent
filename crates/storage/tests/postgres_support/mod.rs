#![allow(dead_code)]
use fagent_storage::*;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

pub fn url() -> String {
    std::env::var("TASK19_POSTGRES_URL")
        .expect("run scripts/task19-check.sh: real fresh PG required")
}

pub fn config() -> PostgresConfig {
    let mut config = PostgresConfig::new(url());
    config.statement_timeout = Duration::from_secs(2);
    config.lock_timeout = Duration::from_millis(300);
    config
}

pub fn setup() -> (Arc<PostgresBackend>, Storage) {
    let backend = Arc::new(PostgresBackend::with_config(config()).unwrap());
    let storage = Storage::from_shared(backend.clone());
    (backend, storage)
}

/// A backend of its own: its node memory starts cold.
pub fn backend() -> PostgresBackend {
    PostgresBackend::with_config(config()).unwrap()
}

pub fn lock_entity_tables(client: &mut postgres::Client) -> postgres::Transaction<'_> {
    let mut lock = client.transaction().unwrap();
    lock.batch_execute(
        "LOCK TABLE fagent_runtime_v1.entities, fagent_runtime_v1.binaries IN ACCESS EXCLUSIVE MODE",
    )
    .unwrap();
    lock
}

pub fn project(storage: &Storage, label: &str) -> Arc<ProjectHandle> {
    storage
        .create_project(&format!("{label}-{}", uuid::Uuid::new_v4().simple()), label)
        .unwrap()
}

pub fn sql() -> postgres::Client {
    postgres::Client::connect(&url(), postgres::NoTls).unwrap()
}

pub fn request(id: &str, revision: u64, key: &str, operations: Vec<Operation>) -> BatchRequest {
    BatchRequest {
        project_id: id.into(),
        expected_revision: Some(revision),
        strict: false,
        idempotency_key: key.into(),
        operations,
    }
}

pub fn page(name: &str) -> Vec<Operation> {
    vec![Operation::CreateNode {
        id: "page".into(),
        kind: NodeKind::Page,
        parent_id: None,
        props: json!({"name": name}),
        index: None,
    }]
}

pub fn rename(name: &str) -> Vec<Operation> {
    vec![Operation::UpdateNode {
        merge: false,
        id: "page".into(),
        props: json!({"name": name}),
    }]
}

/// A schema of the test's own, dropped even when an assertion fails.
pub struct OwnSchema(pub String);

impl OwnSchema {
    pub fn new() -> Self {
        url(); // without a database, panic here and not in `drop`
        Self(format!("fagent_schema_{}", uuid::Uuid::new_v4().simple()))
    }

    pub fn config(&self) -> PostgresConfig {
        let mut config = config();
        config.schema = DatabaseSchema::parse(&self.0).unwrap();
        config
    }

    pub fn storage(&self) -> Storage {
        Storage::new(PostgresBackend::with_config(self.config()).unwrap())
    }

    /// A client whose unqualified names resolve in this schema.
    pub fn sql(&self) -> postgres::Client {
        let mut client = sql();
        client
            .batch_execute(&format!("SET search_path TO \"{}\",pg_catalog", self.0))
            .unwrap();
        client
    }
}

impl Drop for OwnSchema {
    fn drop(&mut self) {
        let _ = sql().batch_execute(&format!("DROP SCHEMA IF EXISTS \"{}\" CASCADE", self.0));
    }
}

pub fn normalized(snapshot: Snapshot) -> serde_json::Value {
    let mut value = serde_json::to_value(snapshot).unwrap();
    for key in ["projectId", "slug", "name"] {
        value.as_object_mut().unwrap().remove(key);
    }
    value
}
