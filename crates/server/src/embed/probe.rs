//! Read-only storage checks for a settings screen's "Test connection". Neither probe creates a
//! data root, a lock file, a project, a schema or a table; see `fagent_storage::probe_root` and
//! `fagent_storage::probe_postgres` for exactly what each one reads.
use super::StorageOptions;
pub use fagent_storage::PostgresProbe;
use fagent_storage::{PostgresConfig, RootProbe, Storage, StorageError};
use std::{fs, path::Path};

/// What opening a SQLite data root would meet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SqliteProbe {
    /// Nothing exists at the path; opening it creates the root.
    Missing,
    /// No backend holds the root; `projects` project directories are in it.
    Available { projects: usize },
    /// Another backend (another process, or another `Storage` in this one) holds the root.
    Locked,
    /// The root is the one this host has open; `projects` comes from the live storage.
    InUseByThisApp { projects: usize },
}

/// Probes the SQLite root at `data_root`. `open` is the storage this host has open with the
/// options it was opened from: when it is the same SQLite root, the answer comes from it and
/// the root is not touched (a second open would fail on its own lock).
pub fn probe_sqlite(
    data_root: &Path,
    open: Option<(&StorageOptions, &Storage)>,
) -> Result<SqliteProbe, StorageError> {
    if let Some((StorageOptions::Sqlite { data_root: live }, storage)) = open {
        if same_path(live, data_root) {
            let projects = storage.list_projects()?.len();
            return Ok(SqliteProbe::InUseByThisApp { projects });
        }
    }
    Ok(match fagent_storage::probe_root(data_root)? {
        RootProbe::Missing => SqliteProbe::Missing,
        RootProbe::Available { projects } => SqliteProbe::Available { projects },
        RootProbe::Locked => SqliteProbe::Locked,
    })
}

/// Probes the PostgreSQL database and schema in `config` with read-only queries, bounded by
/// its timeouts. Blocking: call it off an async reactor (for example `spawn_blocking`).
pub fn probe_postgres(config: &PostgresConfig) -> Result<PostgresProbe, StorageError> {
    fagent_storage::probe_postgres(config)
}

/// Both paths name the same existing directory. A missing path is never the open root.
fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}
