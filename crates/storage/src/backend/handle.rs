use super::{SnapshotCacheIdentity, StorageBackend};
use crate::{
    Asset, BatchFile, BatchFileRequest, BatchRequest, BatchResult, Commit, DryRunResult, Font,
    ImportAssetRequest, ImportAssetResult, ImportAssetsRequest, ImportAssetsResult, PrivacyStatus,
    ProjectMeta, Result, RevisionSnapshot, Snapshot, Store,
};
use serde_json::Value;
use std::{path::PathBuf, sync::Arc};
mod inbox;

/// Cloneable application handle. Choose the implementation at the composition root.
#[derive(Clone)]
pub struct Storage {
    backend: Arc<dyn StorageBackend>,
    /// Local directory holding `<slug>/inbox`; see `with_inbox_root`.
    inbox_root: Option<Arc<PathBuf>>,
}

impl Storage {
    pub fn new(backend: impl StorageBackend + 'static) -> Self {
        Self::from_shared(Arc::new(backend))
    }

    pub fn from_shared(backend: Arc<dyn StorageBackend>) -> Self {
        Self {
            backend,
            inbox_root: None,
        }
    }

    pub fn list_projects(&self) -> Result<Vec<ProjectMeta>> {
        self.backend.list_projects()
    }

    pub fn viewer_auth(&self) -> Option<&dyn crate::ViewerAuthStore> {
        self.backend.viewer_auth()
    }

    pub fn project_meta(&self, key: &str) -> Result<ProjectMeta> {
        self.backend.project_meta(key)
    }

    pub fn update_project_privacy(
        &self,
        key: &str,
        privacy: PrivacyStatus,
    ) -> Result<(ProjectMeta, bool)> {
        self.backend.update_project_privacy(key, privacy)
    }

    pub fn create_project(&self, slug: &str, name: &str) -> Result<Arc<ProjectHandle>> {
        let meta = self.backend.create_project(slug, name)?;
        Ok(self.handle(meta.project_id))
    }

    pub fn open_project(&self, key: &str) -> Result<Arc<ProjectHandle>> {
        let meta = self.backend.project_meta(key)?;
        Ok(self.handle(meta.project_id))
    }

    pub fn snapshot(&self, key: &str) -> Result<Snapshot> {
        self.backend.snapshot(key)
    }
    /// See [`StorageBackend::shared_database`].
    pub fn shared_database(&self, key: &str) -> Result<crate::SharedSnapshot> {
        self.backend.shared_database(key)
    }
    pub fn reader_snapshot(&self, key: &str) -> Result<crate::ScopedRead> {
        self.backend.reader_snapshot(key)
    }

    /// See [`StorageBackend::memory_stats`].
    pub fn memory_stats(&self) -> crate::NodeMemoryStats {
        self.backend.memory_stats()
    }

    /// The projects node memory holds and their estimated bytes. Reads only counters: it
    /// touches no database, waits for no batch and does not count as an access.
    pub fn resident_memory(&self) -> crate::ResidentMemory {
        self.backend.resident_memory()
    }

    /// Drops the project with this ID (not its slug) from node memory; whether it was there.
    /// A batch in flight commits as usual, whoever holds a view of the project keeps that copy
    /// until they let go, and the next access loads the project again. Call it on a blocking
    /// worker: it frees the project.
    pub fn unload_project(&self, project_id: &str) -> bool {
        self.backend.unload_project(project_id)
    }

    /// For the timer of a host, about once a minute: reads and batches apply the idle time and
    /// the memory budget themselves, but with neither every project would stay in RAM.
    pub fn memory_sweep(&self) -> crate::MemorySweep {
        crate::MemorySweep::new(&self.backend)
    }

    /// Whether a project is validated in full when it is loaded into node memory; off until a
    /// host turns it on, at any time. It delays neither the load nor a batch, needs several
    /// times the memory of the project while it runs, and only reports: broken data is served
    /// all the same. Turning it on also validates the projects in memory.
    pub fn set_validate_on_load(&self, on: bool) {
        self.backend.set_validate_on_load(on)
    }

    /// Calls `listener`, instead of the one before, with what those validations find from now
    /// on, on their thread. It must not keep the storage open.
    pub fn on_finding(&self, listener: impl Fn(&crate::Finding) + Send + Sync + 'static) {
        self.backend.on_finding(Arc::new(listener))
    }

    /// What the validation of the project with this ID found, until the project moves on or
    /// leaves node memory. Touches no database.
    pub fn finding(&self, project_id: &str) -> Option<crate::Finding> {
        self.backend.finding(project_id)
    }

    /// See [`StorageBackend::memory_read_failed`].
    pub fn memory_read_failed(&self) {
        self.backend.memory_read_failed()
    }

    /// See [`StorageBackend::scoped_snapshot`].
    pub fn scoped_snapshot(&self, key: &str, target: &str) -> Result<crate::ScopedRead> {
        self.backend.scoped_snapshot(key, target)
    }

    pub fn snapshot_cache_identity(&self, key: &str) -> Result<Option<SnapshotCacheIdentity>> {
        self.backend.snapshot_cache_identity(key)
    }

    pub fn snapshot_with_cache_identity(
        &self,
        key: &str,
    ) -> Result<(Arc<Snapshot>, Option<SnapshotCacheIdentity>)> {
        self.backend.snapshot_with_cache_identity(key)
    }

    /// See [`StorageBackend::latest_view`].
    pub fn latest_view(
        &self,
        key: &str,
    ) -> Result<(Arc<crate::ReadView>, Option<SnapshotCacheIdentity>)> {
        self.backend.latest_view(key)
    }

    /// See [`StorageBackend::database_snapshot`].
    pub fn database_snapshot(
        &self,
        key: &str,
    ) -> Result<(Arc<Snapshot>, Option<SnapshotCacheIdentity>)> {
        self.backend.database_snapshot(key)
    }

    /// See [`StorageBackend::revision_snapshot`].
    pub fn revision_snapshot(&self, key: &str, revision: u64) -> Result<RevisionSnapshot> {
        self.backend.revision_snapshot(key, revision)
    }

    fn handle(&self, project_id: String) -> Arc<ProjectHandle> {
        Arc::new(ProjectHandle {
            storage: self.clone(),
            project_id,
        })
    }
}

impl From<Store> for Storage {
    fn from(store: Store) -> Self {
        let root = store.root.path.clone();
        Self::new(super::SqliteBackend::new(store)).with_inbox_root(root)
    }
}

/// Engine-neutral project facade. It retains a canonical ID, never a connection.
pub struct ProjectHandle {
    storage: Storage,
    project_id: String,
}

impl ProjectHandle {
    pub fn apply_scoped_batch(&self, request: crate::ScopedBatchRequest) -> Result<BatchResult> {
        self.storage.backend.apply_scoped_batch(self.id(), request)
    }
    pub fn dry_run_scoped_batch(&self, request: crate::ScopedBatchRequest) -> Result<DryRunResult> {
        self.storage
            .backend
            .dry_run_scoped_batch(self.id(), request)
    }
    pub fn id(&self) -> &str {
        &self.project_id
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        self.storage.backend.snapshot(self.id())
    }

    /// See [`StorageBackend::revision_snapshot`].
    pub fn revision_snapshot(&self, revision: u64) -> Result<RevisionSnapshot> {
        self.storage.revision_snapshot(self.id(), revision)
    }

    pub fn apply_batch(&self, request: BatchRequest) -> Result<BatchResult> {
        self.storage.backend.apply_batch(self.id(), request)
    }

    pub fn dry_run_batch(&self, request: BatchRequest) -> Result<DryRunResult> {
        self.storage.backend.dry_run_batch(self.id(), request)
    }

    pub fn commits_after(&self, revision: u64, limit: usize) -> Result<Vec<Commit>> {
        self.storage
            .backend
            .commits_after(self.id(), revision, limit)
    }

    pub fn import_asset(&self, request: ImportAssetRequest) -> Result<ImportAssetResult> {
        self.storage.backend.import_asset(self.id(), request)
    }

    pub fn import_assets(&self, request: ImportAssetsRequest) -> Result<ImportAssetsResult> {
        self.storage.backend.import_assets(self.id(), request)
    }

    pub fn read_asset(&self, id: &str) -> Result<(Asset, Vec<u8>)> {
        self.storage.backend.read_asset(self.id(), id)
    }

    pub fn read_font(&self, id: &str) -> Result<(Font, String, Vec<u8>)> {
        self.storage.backend.read_font(self.id(), id)
    }

    /// The JSON operations of a staged file; a `.ocd` path is rejected (the MCP server
    /// compiles source). Reads through `read_batch_file`.
    pub fn read_batch_file_operations(&self, request: &BatchFileRequest) -> Result<Value> {
        crate::batch_file::operations(self.read_batch_file(request)?)
    }

    /// One staged batch file. With an inbox root (`Storage::with_inbox_root`) it is read
    /// from `<root>/<slug>/inbox` for every engine; otherwise the backend's own staging is
    /// used, which is `STAGING_UNSUPPORTED` for PostgreSQL.
    pub fn read_batch_file(&self, request: &BatchFileRequest) -> Result<BatchFile> {
        match self.read_inbox_batch(request)? {
            Some(file) => Ok(file),
            None => self.storage.backend.read_batch_file(self.id(), request),
        }
    }

    pub fn apply_batch_file(&self, request: BatchFileRequest) -> Result<BatchResult> {
        let operations = self.read_batch_file_operations(&request)?;
        self.apply_batch(request.with_operations(operations)?)
    }

    pub fn dry_run_batch_file(&self, request: BatchFileRequest) -> Result<DryRunResult> {
        let operations = self.read_batch_file_operations(&request)?;
        self.dry_run_batch(request.with_operations(operations)?)
    }
}
