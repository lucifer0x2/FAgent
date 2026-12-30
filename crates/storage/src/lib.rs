//! Durable, per-project serialized SQLite storage. No network or render work runs
//! inside a transaction. All public errors are safe for a client response.
pub use fagent_scene_input::read_scope::ReadView;
pub use fagent_scene_input::*;

mod asset_import;
mod assets;
pub use assets::signature_matches as media_signature_matches;
mod backend;
mod batch;
mod concurrent;
pub use concurrent::conflict_keys;
mod scoped;
pub use scoped::{edit_context, ScopedBatchRequest};
mod batch_file;
pub use backend::{ProjectHandle, SnapshotCacheIdentity, SqliteBackend, Storage, StorageBackend};
pub use batch::DryRunResult;
pub use batch_file::{BatchFile, BatchFileRequest};
mod backup;
mod bundle;
mod bundle_history;
mod bundle_import;
mod bundle_validation;
mod db;
mod font_axes;
mod fonts;
mod image_size;
pub use image_size::image_size;
mod inbox;
pub use inbox::MAX_SVG_BYTES;
mod memory;
mod revision_indexes;
mod root_probe;
pub use memory::{
    Finding, FindingListener, MemorySweep, NodeMemoryStats, ResidentMemory, ResidentProject,
    ScopedRead,
};
pub use revision_indexes::{RevisionIndexes, SharedSnapshot};
pub use root_probe::{probe_root, RootProbe};
mod migration;
mod past;
pub use past::{RevisionSnapshot, MAX_COMMIT_IMAGE_BYTES, MAX_REWIND_BYTES, MAX_REWIND_COMMITS};
mod persistence;
mod postgres;
mod project;
pub use postgres::{
    is_redacted_postgres_url, probe_postgres, DatabaseSchema, PostgresBackend, PostgresConfig,
    PostgresProbe, DEFAULT_DATABASE_SCHEMA,
};
mod store;
mod support;
mod viewer_auth;
pub use bundle::{BundleFile, BundleManifest, ProjectBundle, MAX_BUNDLE_BYTES};
use db::*;
use fs2::FileExt;
pub use project::Project;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use store::Root;
pub use store::Store;
use support::*;
use validate::Candidate;
pub use viewer_auth::{ViewerAuthConfig, ViewerAuthStore, ViewerSession};
