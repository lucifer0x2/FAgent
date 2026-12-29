//! One accepted project revision and the frames resolved from it so far. The browser engine
//! parses its own snapshot; a native host hands over the view it shares with its node memory
//! and its panels, and nothing is copied.
use super::{Result, THEME};
use fagent_scene_wasm::read_scope::{ScopeIndex, ScopedSnapshot, SharedResources};
use fagent_scene_wasm::{ResolvedNodes, Snapshot};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
mod shared;

pub(super) struct Accepted {
    pub(super) project_id: String,
    pub(super) revision: u64,
    design: Design,
    /// Token, style, asset and font maps, built once per revision for every frame.
    resources: SharedResources,
    /// Frames resolved at this revision by frame id; keys, fonts and compute of one frame
    /// share one pass. A frame resolves only its own closure (its subtree, the masters it
    /// uses and its ancestors), never the whole project: on a project with ~200k expanded
    /// nodes, resolving everything took seconds before any frame of a small page drew.
    resolved: RefCell<HashMap<String, Arc<ResolvedNodes>>>,
    #[cfg(not(target_arch = "wasm32"))]
    digests: RefCell<shared::Digests>,
}

enum Design {
    Parsed {
        snapshot: Box<Snapshot>,
        /// Node positions, children and instance users, built once per revision.
        index: Arc<ScopeIndex>,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Shared(shared::Shared),
}

impl Accepted {
    pub(super) fn new(snapshot: Snapshot) -> Self {
        let (project_id, revision) = (snapshot.project_id.clone(), snapshot.revision);
        let index = Arc::new(ScopeIndex::new(&snapshot));
        let snapshot = Box::new(snapshot);
        Self::of(project_id, revision, Design::Parsed { snapshot, index })
    }

    fn of(project_id: String, revision: u64, design: Design) -> Self {
        Self {
            project_id,
            revision,
            design,
            resources: SharedResources::default(),
            resolved: RefCell::default(),
            #[cfg(not(target_arch = "wasm32"))]
            digests: RefCell::default(),
        }
    }

    /// What a resolved frame is computed with besides its nodes: the project's identity, fonts,
    /// assets and notes. Only a parsed snapshot has all the nodes too.
    pub(super) fn header(&self) -> &Snapshot {
        match &self.design {
            Design::Parsed { snapshot, .. } => snapshot,
            #[cfg(not(target_arch = "wasm32"))]
            Design::Shared(shared) => shared.header(),
        }
    }

    /// Scoped reads of this revision: each frame checks its own ancestry and resolves its
    /// own closure (`resolve_frame`); the project is not validated as a whole here.
    fn scoped(&self) -> ScopedSnapshot<'_> {
        let scoped = match &self.design {
            Design::Parsed { snapshot, index } => {
                ScopedSnapshot::from_validated(snapshot, Arc::clone(index))
            }
            #[cfg(not(target_arch = "wasm32"))]
            Design::Shared(shared) => shared.scoped(),
        };
        scoped.with_resources(&self.resources)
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
