//! A read-only check of a PostgreSQL database for a settings screen. It opens one connection
//! with the configured limits, runs catalog and count queries in a READ ONLY transaction and
//! rolls it back: it never creates the runtime schema, its tables or a project, so it never goes
//! through `PostgresBackend::with_config` (which initializes the schema).
use super::*;
use ::postgres::{Client, NoTls};
use std::sync::mpsc;

/// What `PostgresBackend::with_config` would find in the configured database and schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostgresProbe {
    /// The runtime schema, its registry and the projects table exist.
    Ready {
        server_version: String,
        projects: u64,
    },
    /// The runtime tables are missing (the schema itself may exist); opening the database
    /// creates them.
    Uninitialized {
        server_version: String,
        schema_exists: bool,
    },
}

/// Connects with `config` and reports the database state. The wait is bounded by the
/// connect, statement and operation timeouts; errors carry fixed, client-safe messages
/// (`STORAGE_UNAVAILABLE`, `STORAGE_FAILED`, `VALIDATION_FAILED`, `SCHEMA_UNSUPPORTED`) and never
/// echo the connection string.
pub fn probe_postgres(config: &PostgresConfig) -> Result<PostgresProbe> {
    let driver = config.driver()?;
    let schema = config.schema.clone();
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("fagent-pg-probe".into())
        .spawn(move || {
            let result = driver
                .connect(NoTls)
                .map_err(sql)
                .and_then(|mut client| inspect(&mut client, &schema));
            let _ = sender.send(result);
        })
        .map_err(|_| unavailable())?;
    receiver
        .recv_timeout(config.operation_timeout)
        .map_err(|_| unavailable())?
}

fn inspect(client: &mut Client, schema: &DatabaseSchema) -> Result<PostgresProbe> {
    let mut tx = client
        .build_transaction()
        .read_only(true)
        .start()
        .map_err(sql)?;
    let server_version: String = tx
        .query_one("SELECT current_setting('server_version')", &[])
        .map_err(sql)?
        .get(0);
    let schema_exists = tx
        .query_opt(
            "SELECT 1 FROM pg_catalog.pg_namespace WHERE nspname=$1",
            &[&schema.as_str()],
        )
        .map_err(sql)?
        .is_some();
    let tables: Vec<String> = tx
        .query(
            "SELECT c.relname::text FROM pg_catalog.pg_class c
             JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
             WHERE n.nspname=$1 AND c.relkind IN ('r','p')
               AND c.relname IN ('schema_registry','projects')",
            &[&schema.as_str()],
        )
        .map_err(sql)?
        .iter()
        .map(|row| row.get(0))
        .collect();
    let has = |name: &str| tables.iter().any(|table| table == name);
    let version: Option<i32> = if has("schema_registry") {
        tx.query_opt(
            &format!(
                "SELECT version FROM {}.schema_registry WHERE singleton",
                schema.quoted()
            ),
            &[],
        )
        .map_err(sql)?
        .map(|row| row.get(0))
    } else {
        None
    };
    let result = match version {
        Some(1) if has("projects") => {
            let projects: i64 = tx
                .query_one(
                    &format!("SELECT count(*) FROM {}.projects", schema.quoted()),
                    &[],
                )
                .map_err(sql)?
                .get(0);
            PostgresProbe::Ready {
                server_version,
                projects: projects.max(0) as u64,
            }
        }
        Some(1) | None => PostgresProbe::Uninitialized {
            server_version,
            schema_exists,
        },
        Some(_) => {
            return Err(crate::StorageError::new(
                "SCHEMA_UNSUPPORTED",
                "Database schema requires a supported migration",
            ))
        }
    };
    tx.rollback().map_err(sql)?;
    Ok(result)
}
