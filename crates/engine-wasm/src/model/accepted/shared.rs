//! The part of an accepted revision that only native hosts use: a view shared with the rest of
//! the process, and what lets a frame's resolved nodes go once it is computed.
use super::{Accepted, Design};
use crate::model::{Model, Result, THEME};
use fagent_scene_wasm::read_scope::{ReadView, ScopedSnapshot};
use fagent_scene_wasm::{frame_keys_with, FrameKeyRequest, Snapshot};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// Content digests by frame id, with the viewport they are for.
pub(super) type Digests = HashMap<String, ([f64; 2], String)>;

pub(super) struct Shared {
    view: Arc<ReadView>,
    header: Arc<Snapshot>,
}

impl Shared {
    fn new(view: Arc<ReadView>) -> Self {
        let mut header = Arc::clone(view.metadata());
        // A view keeps its notes beside the nodes, and node memory its resources in the order
        // they came; frames read all of them from the header, as a snapshot lists them.
        if view.source().note_count() > 0 {
            let header = Arc::make_mut(&mut header);
            header.notes = view.source().notes().cloned().collect();
            // A note on a component counts for all its instances, which are found by these.
            let source = view.source();
            let noted: BTreeSet<&str> = source.notes().map(|n| n.node_id.as_str()).collect();
            let instances = noted.into_iter().flat_map(|id| source.component_users(id));
            header.nodes = instances
                .filter_map(|id| source.node(id).cloned())
                .collect();
        }
        if !header.fonts.is_sorted_by(|a, b| a.id <= b.id) {
            let header = Arc::make_mut(&mut header);
            header.fonts.sort_by(|a, b| a.id.cmp(&b.id));
        }
        if !header.assets.is_sorted_by(|a, b| a.id <= b.id) {
            let header = Arc::make_mut(&mut header);
            header.assets.sort_by(|a, b| a.id.cmp(&b.id));
        }
        Self { view, header }
    }

    pub(super) fn header(&self) -> &Snapshot {
        &self.header
    }

    pub(super) fn scoped(&self) -> ScopedSnapshot<'_> {
        self.view.scoped()
    }
}

impl Model {
    /// [`Model::load_snapshot`] from a view that others read too: the engine keeps no nodes of
    /// its own.
    pub fn load_view(&mut self, view: Arc<ReadView>) {
        let shared = Shared::new(view);
        let (project_id, revision) = (shared.header.project_id.clone(), shared.header.revision);
        self.accept(Accepted::of(project_id, revision, Design::Shared(shared)));
    }

    /// The content digest of one frame, as [`Model::frame_keys`] answers it.
    pub fn frame_digest(&self, revision: u64, frame_id: &str, size: [f64; 2]) -> Result<String> {
        let accepted = self.accepted(revision)?;
        if let Some((of, digest)) = accepted.digests.borrow().get(frame_id) {
            if *of == size {
                return Ok(digest.clone());
            }
        }
        let request = FrameKeyRequest {
            frame_id: frame_id.to_owned(),
            width: size[0],
            height: size[1],
        };
        let resolve = |id: &str| accepted.resolved(id);
        let mut keys = frame_keys_with(accepted.header(), &[request], THEME, resolve)?;
        let key = keys.remove(0);
        if let Some(error) = key.error {
            return Err(error);
        }
        let digest = key.digest.unwrap_or_default();
        let mut digests = accepted.digests.borrow_mut();
        digests.insert(frame_id.to_owned(), (size, digest.clone()));
        Ok(digest)
    }

    /// Lets go of a frame's resolved nodes, which only its digest, fonts and compute read. They
    /// weigh more than its scene, and are resolved again when they are needed again.
    pub fn forget_resolved(&self, frame_id: &str) {
        if let Some(accepted) = &self.accepted {
            accepted.resolved.borrow_mut().remove(frame_id);
        }
    }

    /// Frames whose resolved nodes are kept.
    pub fn resolved_frames(&self) -> usize {
        let accepted = self.accepted.as_ref();
        accepted.map_or(0, |accepted| accepted.resolved.borrow().len())
    }
}
