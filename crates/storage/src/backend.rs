//! Engine-neutral, blocking storage operations used by the application runtime.
//!
//! Call these operations on a blocking worker. Implementations must bound waits and
//! release transactions before returning; callers may render or stream the result.
use crate::{
    Asset, BatchFile, BatchFileRequest, BatchRequest, BatchResult, Commit, DryRunResult, Font,
    ImportAssetRequest, ImportAssetResult, ImportAssetsRequest, ImportAssetsResult, PrivacyStatus,
    ProjectMeta, Result, RevisionSnapshot, Snapshot, StorageError,
};
use serde_json::Value;
use std::sync::Arc;

mod handle;
mod pins;
pub(crate) mod sqlite;
pub use handle::{ProjectHandle, Storage};
pub use sqlite::SqliteBackend;

/// The identity of one immutable snapshot representation within a Storage.
/// A backend that opts in must change this identity whenever any field in the
/// snapshot changes, including changes outside a normal revisioned commit.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct SnapshotCacheIdentity {
    pub project_id: String,
    pub schema_version: u32,
    pub revision: u64,
    pub incarnation: String,
    pub asset_readiness: Vec<bool>,
}

/// One domain contract for a complete storage implementation.
///
/// Project lookup accepts canonical IDs or slugs. Returned metadata identifies
/// the canonical project; requests must remain scoped to that ID. Backends own
/// validation, atomic rollback, revision conflicts, durable commits, idempotent
/// replay/key collisions, and exact resource bytes. Dry runs perform the same
/// validation without changing state. Errors use the shared client-safe codes.
///
/// Domain operations require explicit implementations. Snapshot cache identity
/// is optional. Engine-specific maintenance such as WAL checkpoints and SQLite
/// bundles remains on `Store` and `Project`, outside this contract.
pub trait StorageBackend: Send + Sync {
    fn apply_scoped_batch(
        &self,
        _project: &str,
        _request: crate::ScopedBatchRequest,
    ) -> Result<BatchResult> {
        Err(StorageError::new(
            "STORAGE_UNSUPPORTED",
            "This backend does not support scoped concurrency",
        ))
    }
    fn dry_run_scoped_batch(
        &self,
        _project: &str,
        _request: crate::ScopedBatchRequest,
    ) -> Result<DryRunResult> {
        Err(StorageError::new(
            "STORAGE_UNSUPPORTED",
            "This backend does not support scoped concurrency",
        ))
    }
    /// Optional workspace-wide viewer authentication for embedders with custom backends.
    fn viewer_auth(&self) -> Option<&dyn crate::ViewerAuthStore> {
        None
    }

    fn list_projects(&self) -> Result<Vec<ProjectMeta>>;
    fn create_project(&self, slug: &str, name: &str) -> Result<ProjectMeta>;
    fn project_meta(&self, key: &str) -> Result<ProjectMeta>;
    /// Persist access policy outside the authored snapshot and report whether it changed.
    fn update_project_privacy(
        &self,
        _key: &str,
        _privacy: PrivacyStatus,
    ) -> Result<(ProjectMeta, bool)> {
        Err(StorageError::new(
            "STORAGE_UNSUPPORTED",
            "This storage backend does not support updating project privacy",
        ))
    }
    /// The latest revision as a full snapshot. Builtin backends copy it from node
    /// memory when memory holds the revision and incarnation the database reports,
    /// and read the database otherwise.
    fn snapshot(&self, project: &str) -> Result<Snapshot>;
    /// The database snapshot with read indexes, never served by node memory: the
    /// fallback when a reader fails on a memory view. Custom backends without
    /// authoritative identity never share derived state.
    fn shared_database(&self, project: &str) -> Result<crate::SharedSnapshot> {
        let (snapshot, _) = self.database_snapshot(project)?;
        let indexes = Arc::new(crate::RevisionIndexes::new(&snapshot.nodes));
        Ok(crate::SharedSnapshot::untrusted(snapshot, indexes))
    }
    /// The snapshot for a scoped read of `target` (a node, frame or page ID, or a
    /// virtual instance ID). Builtin backends hand out an immutable whole-project
    /// view from node memory when it is fresh; otherwise this is the database snapshot.
    /// Use SharedSnapshot::scoped for payloads; a memory view's Snapshot holds only
    /// header/resources, rather than a serializable full project.
    fn scoped_snapshot(&self, project: &str, target: &str) -> Result<crate::ScopedRead> {
        let _ = target;
        self.shared_database(project)
            .map(crate::ScopedRead::database)
    }
    /// Latest read capability for project-wide authored reads and resource metadata.
    /// Its header may omit nodes; explicit full snapshot APIs remain unchanged.
    fn reader_snapshot(&self, project: &str) -> Result<crate::ScopedRead> {
        self.scoped_snapshot(project, "")
    }
    /// The latest revision as an immutable view, with the identity of the same read. Builtin
    /// backends hand out the view node memory publishes, so a caller that keeps it holds no
    /// second copy of the project.
    fn latest_view(
        &self,
        project: &str,
    ) -> Result<(Arc<crate::ReadView>, Option<SnapshotCacheIdentity>)> {
        let (snapshot, identity) = self.snapshot_with_cache_identity(project)?;
        let view = crate::ReadView::new(Arc::unwrap_or_clone(snapshot));
        Ok((Arc::new(view), identity))
    }
    /// Counters of the node-memory adapter; zero for backends without one.
    fn memory_stats(&self) -> crate::NodeMemoryStats {
        crate::NodeMemoryStats::default()
    }
    /// The projects node memory holds, without touching the database; none for backends
    /// without one.
    fn resident_memory(&self) -> crate::ResidentMemory {
        crate::ResidentMemory::default()
    }
    /// Drops a project from node memory and reports whether it was there. The next access
    /// loads it again; whoever holds its view keeps that copy until they let go.
    fn unload_project(&self, _project_id: &str) -> bool {
        false
    }
    /// Drops the projects that were idle for too long or exceed the memory budget.
    fn expire_memory(&self) {}
    /// Whether a project that is loaded into node memory is validated in full, on a thread of
    /// its own and only to report what is broken ([`crate::Finding`]).
    fn set_validate_on_load(&self, _on: bool) {}
    /// Who is told what those validations find; one at a time.
    fn on_finding(&self, _listener: crate::FindingListener) {}
    /// What the validation of a project in node memory found, while it is at that revision.
    fn finding(&self, _project_id: &str) -> Option<crate::Finding> {
        None
    }
    /// A reader failed on a memory view and the read was served again from the
    /// database snapshot.
    fn memory_read_failed(&self) {}
    /// Authoritative lookup by ID or slug. A source error must propagate.
    /// Backends that cannot provide a cheap, reliable probe return None.
    fn snapshot_cache_identity(&self, _project: &str) -> Result<Option<SnapshotCacheIdentity>> {
        Ok(None)
    }
    /// The latest full snapshot (as `snapshot`) with the identity of the same read;
    /// a cache fill must use this identity. None makes the snapshot eligible to
    /// serve without populating a cache. The snapshot is shared so read-only
    /// callers, such as response encoding, avoid another copy.
    fn snapshot_with_cache_identity(
        &self,
        project: &str,
    ) -> Result<(Arc<Snapshot>, Option<SnapshotCacheIdentity>)> {
        self.snapshot(project)
            .map(|snapshot| (Arc::new(snapshot), None))
    }
    /// The latest revision read from the database only, with the identity of the
    /// same read; node memory never serves it. Backends without node memory keep
    /// this default: their full snapshot already comes from their source.
    fn database_snapshot(
        &self,
        project: &str,
    ) -> Result<(Arc<Snapshot>, Option<SnapshotCacheIdentity>)> {
        self.snapshot_with_cache_identity(project)
    }
    /// The full snapshot at `revision`, or the range that can be rebuilt. Builtin
    /// backends rewind the latest snapshot with per-commit before-images within a
    /// bounded window (`MAX_REWIND_COMMITS`, `MAX_REWIND_BYTES`); this default serves
    /// the latest revision only.
    fn revision_snapshot(&self, project: &str, revision: u64) -> Result<RevisionSnapshot> {
        let (snapshot, _) = self.snapshot_with_cache_identity(project)?;
        let current = snapshot.revision;
        Ok(match revision == current {
            true => RevisionSnapshot::Ready(Arc::unwrap_or_clone(snapshot)),
            false => RevisionSnapshot::Unavailable {
                current,
                oldest: current,
            },
        })
    }
    fn apply_batch(&self, project: &str, request: BatchRequest) -> Result<BatchResult>;
    fn dry_run_batch(&self, project: &str, request: BatchRequest) -> Result<DryRunResult>;
    fn commits_after(&self, project: &str, revision: u64, limit: usize) -> Result<Vec<Commit>>;
    fn import_asset(&self, project: &str, request: ImportAssetRequest)
        -> Result<ImportAssetResult>;
    /// Several assets committed atomically as one revision (see `ImportAssetsRequest`).
    fn import_assets(
        &self,
        project: &str,
        request: ImportAssetsRequest,
    ) -> Result<ImportAssetsResult>;
    fn read_asset(&self, project: &str, id: &str) -> Result<(Asset, Vec<u8>)>;
    fn read_font(&self, project: &str, id: &str) -> Result<(Font, String, Vec<u8>)>;
    /// Reads data-only operations from backend-owned staging. The legacy path is
    /// interpreted and contained by the backend, never by a shared local-FS layer.
    /// A backend without staging must return an explicit unsupported error.
    fn read_batch_file_operations(
        &self,
        project: &str,
        request: &BatchFileRequest,
    ) -> Result<Value>;
    /// A staged JSON operation array, or OCD source for a `.ocd` path, under the same
    /// containment as `read_batch_file_operations`. Backends without source staging keep
    /// this default: JSON as before, and an explicit unsupported error for source.
    fn read_batch_file(&self, project: &str, request: &BatchFileRequest) -> Result<BatchFile> {
        if request.is_source() {
            return Err(StorageError::new(
                "STAGING_UNSUPPORTED",
                &format!(
                    "This storage backend does not stage OCD source files; {}",
                    crate::inbox::NEEDS_DATA_ROOT
                ),
            ));
        }
        self.read_batch_file_operations(project, request)
            .map(BatchFile::Operations)
    }
}
