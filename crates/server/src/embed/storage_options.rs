//! The storage engine a host opens, as typed configuration. Reading `DATABASE_*` and the data
//! root from flags or the environment stays in the `fagent-server` binary's startup code.
use fagent_storage::{PostgresBackend, PostgresConfig, Storage, Store};
use std::path::{Path, PathBuf};

/// Error of [`StorageOptions::open`]; its messages are client safe and never echo a URL.
pub type OpenError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Clone)]
pub enum StorageOptions {
    /// Projects live under `data_root`, which `open` creates and locks (`DATA_ROOT_LOCKED`
    /// when another backend holds it).
    Sqlite { data_root: PathBuf },
    /// `data_root` holds only the `<slug>/inbox` directories that asset imports and batch
    /// files read; creating a project creates its directory.
    Postgres {
        config: PostgresConfig,
        data_root: PathBuf,
    },
}

impl StorageOptions {
    /// The data root of either engine.
    pub fn data_root(&self) -> &Path {
        match self {
            Self::Sqlite { data_root } | Self::Postgres { data_root, .. } => data_root,
        }
    }

    /// Opens the storage. SQLite locks the root; PostgreSQL connects with the configured
    /// limits and initializes the runtime schema when it is missing, as `fagent-server` does.
    pub fn open(&self) -> Result<Storage, OpenError> {
        match self {
            Self::Sqlite { data_root } => Ok(Store::open(data_root)?.into()),
            Self::Postgres { config, data_root } => {
                let backend = PostgresBackend::with_config(config.clone()).map_err(|_| {
                    "PostgreSQL startup failed. Check DATABASE_URL and database access"
                })?;
                Ok(Storage::new(backend).with_inbox_root(data_root.clone()))
            }
        }
    }
}
