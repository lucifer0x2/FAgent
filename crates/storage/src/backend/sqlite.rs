use super::{pins::ProjectPins, SnapshotCacheIdentity, StorageBackend};
use crate::{
    Asset, BatchFile, BatchFileRequest, BatchRequest, BatchResult, Commit, DryRunResult, Font,
    ImportAssetRequest, ImportAssetResult, ImportAssetsRequest, ImportAssetsResult, PrivacyStatus,
    ProjectMeta, Result, RevisionSnapshot, Snapshot, Store,
};
use serde_json::Value;
use std::sync::Arc;

pub(crate) mod identity;
mod viewer_auth;

/// Default adapter. All domain writes and validation use the existing SQLite
/// implementation; bounded project pins preserve its hot writer/registry path.
pub struct SqliteBackend {
    store: Store,
    pins: ProjectPins,
}

impl SqliteBackend {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            pins: ProjectPins::default(),
        }
    }

    /// The database shared snapshot with the identity of the same read.
    fn shared_with_identity(&self, project: &str) -> Result<crate::memory::Loaded> {
        let (snapshot, identity) = self.database_snapshot(project)?;
        let indexes = Arc::new(crate::RevisionIndexes::new(&snapshot.nodes));
        Ok((
            crate::SharedSnapshot::committed(snapshot, indexes),
            identity,
        ))
    }
}

impl StorageBackend for SqliteBackend {
    fn apply_scoped_batch(
        &self,
        project: &str,
        request: crate::ScopedBatchRequest,
    ) -> Result<BatchResult> {
        self.pins
            .open(&self.store, project)?
            .apply_scoped_batch(request)
    }
    fn dry_run_scoped_batch(
        &self,
        project: &str,
        request: crate::ScopedBatchRequest,
    ) -> Result<DryRunResult> {
        self.pins
            .open(&self.store, project)?
            .dry_run_scoped_batch(request)
    }
    fn viewer_auth(&self) -> Option<&dyn crate::ViewerAuthStore> {
        Some(self)
    }

    fn list_projects(&self) -> Result<Vec<ProjectMeta>> {
        self.store.list_projects()
    }

    fn create_project(&self, slug: &str, name: &str) -> Result<ProjectMeta> {
        let project = self.store.create_project(slug, name)?;
        let meta = crate::read_meta(&project.reader()?)?;
        self.pins.pin(slug, &project);
        Ok(meta)
    }

    fn project_meta(&self, key: &str) -> Result<ProjectMeta> {
        self.pins.metadata(&self.store, key)
    }

    fn update_project_privacy(
        &self,
        key: &str,
        privacy: PrivacyStatus,
    ) -> Result<(ProjectMeta, bool)> {
        self.pins.open(&self.store, key)?.update_privacy(privacy)
    }

    fn snapshot(&self, project: &str) -> Result<Snapshot> {
        self.snapshot_with_cache_identity(project)
            .map(|(snapshot, _)| Arc::unwrap_or_clone(snapshot))
    }

    fn snapshot_cache_identity(&self, project: &str) -> Result<Option<SnapshotCacheIdentity>> {
        self.pins
            .read(&self.store, project, identity::probe)
            .map(|(_, identity)| identity)
    }

    fn shared_database(&self, project: &str) -> Result<crate::SharedSnapshot> {
        self.shared_with_identity(project).map(|(shared, _)| shared)
    }

    fn scoped_snapshot(&self, project: &str, target: &str) -> Result<crate::ScopedRead> {
        self.store.root.memory.scoped_read(
            target,
            || self.snapshot_cache_identity(project),
            || self.shared_with_identity(project),
        )
    }

    fn memory_stats(&self) -> crate::NodeMemoryStats {
        self.store.root.memory.stats()
    }

    fn resident_memory(&self) -> crate::ResidentMemory {
        self.store.root.memory.resident_memory()
    }

    fn unload_project(&self, project_id: &str) -> bool {
        self.store.root.memory.evict(project_id)
    }

    fn expire_memory(&self) {
        self.store.root.memory.expire()
    }

    fn set_validate_on_load(&self, on: bool) {
        self.store.root.memory.set_validate_on_load(on)
    }

    fn on_finding(&self, listener: crate::FindingListener) {
        self.store.root.memory.on_finding(listener)
    }

    fn finding(&self, project_id: &str) -> Option<crate::Finding> {
        self.store.root.memory.finding(project_id)
    }

    fn memory_read_failed(&self) {
        self.store.root.memory.read_failed()
    }

    fn snapshot_with_cache_identity(
        &self,
        project: &str,
    ) -> Result<(Arc<Snapshot>, Option<SnapshotCacheIdentity>)> {
        self.store.root.memory.full_read(
            || self.snapshot_cache_identity(project),
            || self.database_snapshot(project),
        )
    }

    fn latest_view(
        &self,
        project: &str,
    ) -> Result<(Arc<crate::ReadView>, Option<SnapshotCacheIdentity>)> {
        self.store.root.memory.view_read(
            || self.snapshot_cache_identity(project),
            || self.database_snapshot(project),
        )
    }

    fn database_snapshot(
        &self,
        project: &str,
    ) -> Result<(Arc<Snapshot>, Option<SnapshotCacheIdentity>)> {
        self.pins
            .read(&self.store, project, identity::snapshot)
            .map(|(_, (snapshot, identity))| (Arc::new(snapshot), identity))
    }

    fn revision_snapshot(&self, project: &str, revision: u64) -> Result<RevisionSnapshot> {
        let (current, _) = self.snapshot_with_cache_identity(project)?;
        crate::past::rebuild(current, revision, |revision, current| {
            self.pins
                .open(&self.store, project)?
                .before_images(revision, current)
        })
    }

    fn apply_batch(&self, project: &str, request: BatchRequest) -> Result<BatchResult> {
        self.pins.open(&self.store, project)?.apply_batch(request)
    }

    fn dry_run_batch(&self, project: &str, request: BatchRequest) -> Result<DryRunResult> {
        self.pins.open(&self.store, project)?.dry_run_batch(request)
    }

    fn commits_after(&self, project: &str, revision: u64, limit: usize) -> Result<Vec<Commit>> {
        self.pins
            .open(&self.store, project)?
            .commits_after(revision, limit)
    }

    fn import_asset(
        &self,
        project: &str,
        request: ImportAssetRequest,
    ) -> Result<ImportAssetResult> {
        self.pins.open(&self.store, project)?.import_asset(request)
    }

    fn import_assets(
        &self,
        project: &str,
        request: ImportAssetsRequest,
    ) -> Result<ImportAssetsResult> {
        self.pins.open(&self.store, project)?.import_assets(request)
    }

    fn read_asset(&self, project: &str, id: &str) -> Result<(Asset, Vec<u8>)> {
        self.pins.open(&self.store, project)?.read_asset(id)
    }

    fn read_font(&self, project: &str, id: &str) -> Result<(Font, String, Vec<u8>)> {
        self.pins.open(&self.store, project)?.read_font(id)
    }

    fn read_batch_file_operations(
        &self,
        project: &str,
        request: &BatchFileRequest,
    ) -> Result<Value> {
        self.pins
            .open(&self.store, project)?
            .read_batch_file_operations(request)
    }

    fn read_batch_file(&self, project: &str, request: &BatchFileRequest) -> Result<BatchFile> {
        self.pins
            .open(&self.store, project)?
            .read_batch_file(request)
    }
}
