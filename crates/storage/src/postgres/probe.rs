//! A read-only check of a PostgreSQL database for a settings screen. It opens one connection
//! with the configured limits, runs catalog and count queries in a READ ONLY transaction and
//! rolls it back: it never creates the runtime schema, its tables or a project, so it never goes
//! through `PostgresBackend::with_config` (which initializes the schema).
use super::failure::connect;
use super::*;
use std::sync::mpsc;
use tokio_postgres::{Client, NoTls};

/// Upper bound on one probe, whatever `operation_timeout` says: its queries are trivial.
const PROBE_BOUND: Duration = Duration::from_secs(10);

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

/// Connects with `config` and reports the database state. Connect, handshake and queries run
/// under one deadline (`operation_timeout`, at most 10 s) on a private current-thread runtime,
/// so a server that accepts but never answers is dropped at the deadline. Errors carry fixed,
/// client-safe messages (`STORAGE_UNAVAILABLE`, `STORAGE_FAILED`, `VALIDATION_FAILED`,
/// `SCHEMA_UNSUPPORTED`) and never echo the connection string; a refused login says whether the
/// user or password, the database or TLS is in the way. Blocking; safe to call from any thread.
pub fn probe_postgres(config: &PostgresConfig) -> Result<PostgresProbe> {
    let driver = config.async_driver()?;
    let schema = config.schema.clone();
    let bound = config.operation_timeout.min(PROBE_BOUND);
    // A thread of its own: a runtime cannot block inside a caller's tokio runtime.
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("fagent-pg-probe".into())
        .spawn(move || {
            let _ = sender.send(run(&driver, &schema, bound));
        })
        .map_err(|_| unavailable())?;
    receiver.recv().map_err(|_| unavailable())?
}

fn run(
    driver: &tokio_postgres::Config,
    schema: &DatabaseSchema,
    bound: Duration,
) -> Result<PostgresProbe> {
    bounded(bound, async {
        let (mut client, connection) = driver
            .connect(NoTls)
            .await
            .map_err(|error| connect(error, driver))?;
        tokio::spawn(connection);
        inspect(&mut client, schema).await
    })
}

/// Runs `work` on a private current-thread runtime and gives up at `bound`. The runtime is shut
/// down in the background: its tasks (the connection) are dropped, closing their sockets, and a
/// blocking task still running (a stalled DNS lookup) is left to finish on its own instead of
/// being waited for, as dropping the runtime would.
fn bounded<T>(bound: Duration, work: impl std::future::Future<Output = Result<T>>) -> Result<T> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| unavailable())?;
    let result = runtime.block_on(async {
        tokio::time::timeout(bound, work)
            .await
            .map_err(|_| unavailable())?
    });
    runtime.shutdown_background();
    result
}

async fn inspect(client: &mut Client, schema: &DatabaseSchema) -> Result<PostgresProbe> {
    let tx = client
        .build_transaction()
        .read_only(true)
        .start()
        .await
        .map_err(sql)?;
    let server_version: String = tx
        .query_one("SELECT current_setting('server_version')", &[])
        .await
        .map_err(sql)?
        .get(0);
    let schema_exists = tx
        .query_opt(
            "SELECT 1 FROM pg_catalog.pg_namespace WHERE nspname=$1",
            &[&schema.as_str()],
        )
        .await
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
        .await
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
        .await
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
                .await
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
    tx.rollback().await.map_err(sql)?;
    Ok(result)
}

#[cfg(test)]
#[path = "probe_tests.rs"]
mod tests;
