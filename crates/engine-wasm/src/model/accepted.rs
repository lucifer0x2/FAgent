//! One accepted project revision: the snapshot the page sent, its read index and the
//! frames resolved from it so far.
use super::{Result, THEME};
use fagent_scene_wasm::read_scope::{ScopeIndex, ScopedSnapshot, SharedResources};
use fagent_scene_wasm::{ResolvedNodes, Snapshot};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

pub(super) struct Accepted {
    pub(super) project_id: String,
    pub(super) revision: u64,
    pub(super) snapshot: Snapshot,
    /// Node positions, children and instance users, built once per revision.
    index: Arc<ScopeIndex>,
    /// Token, style, asset and font maps, built once per revision for every frame.
    resources: SharedResources,
    /// Frames resolved at this revision by frame id; keys, fonts and compute of one frame
    /// share one pass. A frame resolves only its own closure (its subtree, the masters it
    /// uses and its ancestors), never the whole project: on a project with ~200k expanded
    /// nodes, resolving everything took seconds before any frame of a small page drew.
    resolved: RefCell<HashMap<String, Arc<ResolvedNodes>>>,
}

impl Accepted {
    pub(super) fn new(snapshot: Snapshot) -> Self {
        Self {
            project_id: snapshot.project_id.clone(),
            revision: snapshot.revision,
            index: Arc::new(ScopeIndex::new(&snapshot)),
            resources: SharedResources::default(),
            snapshot,
            resolved: RefCell::default(),
        }
    }

    /// Scoped reads of this revision: each frame checks its own ancestry and resolves its
    /// own closure (`resolve_frame`); the project is not validated as a whole here.
    fn scoped(&self) -> ScopedSnapshot<'_> {
        ScopedSnapshot::from_validated(&self.snapshot, Arc::clone(&self.index))
            .with_resources(&self.resources)
    }

    /// This frame resolved for the engine theme, once per revision.
    pub(super) fn resolved(&self, frame_id: &str) -> Result<Arc<ResolvedNodes>> {
        if let Some(resolved) = self.resolved.borrow().get(frame_id) {
            return Ok(Arc::clone(resolved));
        }
        let resolved = Arc::new(self.scoped().resolve_frame(frame_id, THEME)?);
        (self.resolved.borrow_mut()).insert(frame_id.to_owned(), Arc::clone(&resolved));
        Ok(resolved)
    }
}
