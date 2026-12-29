//! One frame resolved on its own, for snapshots whose whole-project validation is not repeated
//! (the viewer engines): what would cost seconds or gigabytes is refused before any of it is
//! done, so a broken frame fails alone and at once.
use super::input::{frame_error, NO_FRAME};
use super::{ReadScope, ScopedSnapshot};
use crate::input::{too_many_nodes, MAX_FRAME_NODES};
use crate::instances::{too_deep, MAX_TREE_DEPTH};
use crate::validate::structural::{cycle, missing_parent, not_container};
use crate::{NodeKind, ResolvedNodes, Result, StorageError, MAX_NODES};
use std::collections::BTreeSet;

#[cfg(test)]
#[path = "frame_tests.rs"]
mod tests;

/// Most nodes to expand for a frame inside an instance: that one is expanded whole, whatever the
/// frame itself draws of it.
const MAX_AROUND: usize = 20_000;

/// Where a frame is in the authored tree.
struct Place {
    /// Nodes from the page down to it, both included.
    depth: usize,
    /// It is part of an instance: a virtual node of it, or in one of its slots.
    in_instance: bool,
}

impl Place {
    /// The most nodes to expand for the frame, without its ancestors.
    fn limit(&self) -> usize {
        match self.in_instance {
            true => MAX_AROUND,
            false => MAX_FRAME_NODES,
        }
    }

    /// Why more than that are refused. The frame itself may be a small part of its instance.
    fn too_large(&self) -> StorageError {
        match self.in_instance {
            true => {
                let message =
                    format!("Frame is inside an instance of more than {MAX_AROUND} nodes");
                StorageError::new("INVALID_REQUEST", &message)
            }
            false => too_many_nodes(),
        }
    }
}

impl ScopedSnapshot<'_> {
    /// One frame's closure resolved for `theme`: what [`crate::frame_input`] and
    /// `frame_content_basis` read for that frame, without expanding or resolving the rest
    /// of the project. Callers check the viewport budget first, as on the full path.
    ///
    /// For snapshots whose whole-project validation is not repeated (the viewer engines):
    /// the node cap, the frame's own ancestry and the depth and size of what is below it are
    /// checked here, so corrupt stored rows (a missing parent, a cycle, an endless chain) fail
    /// this frame with full validation's error instead of drawing it. Property-level validity
    /// stays with the server's commit checks.
    pub fn resolve_frame(&self, frame_id: &str, theme: &str) -> Result<ResolvedNodes> {
        if self.node_count() > MAX_NODES {
            let message = format!("Project exceeds {MAX_NODES} authored nodes");
            return Err(StorageError::validation("nodes", &message));
        }
        self.check_theme(theme)?;
        // Ancestry first: expansion would meet a cycle only as its depth limit.
        let place = self.place(frame_id)?;
        let expanded = match &place {
            Some(place) => {
                self.check_below(frame_id, place)?;
                // The ancestors are read for their themes, and drawn by no frame.
                let limit = place.limit() + place.depth - 1;
                self.expand_within(ReadScope::Target(frame_id), limit)
            }
            None => self.expand_nodes(ReadScope::Target(frame_id)),
        };
        let (expanded, _) = expanded.map_err(|error| match error.code.as_str() {
            "INSTANCE_LIMIT" => place.as_ref().map_or_else(too_many_nodes, Place::too_large),
            _ => frame_error(error),
        })?;
        let resolved = self.resources()?.resolve(&expanded, theme)?;
        Ok(ResolvedNodes::from_nodes(resolved))
    }

    /// The authored target's parent chain reaches a page root through existing containers,
    /// without a cycle and within the depth limit. Every descendant's chain passes through
    /// the target (one parent per node), so this also rules out cycles below it. `None` for a
    /// target that does not exist, and an error for a page, whose nodes nobody asked for.
    fn place(&self, id: &str) -> Result<Option<Place>> {
        let authored = id.split('/').next().unwrap_or(id);
        let Some(mut node) = self.node(authored) else {
            return Ok(None);
        };
        if node.kind == NodeKind::Page {
            return Err(StorageError::new("INVALID_REQUEST", NO_FRAME));
        }
        let mut in_instance = authored != id;
        let mut seen = BTreeSet::new();
        loop {
            if seen.len() > MAX_TREE_DEPTH {
                return Err(too_deep());
            }
            let Some(parent_id) = node.parent_id.as_deref() else {
                return match node.kind {
                    NodeKind::Page => Ok(Some(Place {
                        depth: seen.len() + 1,
                        in_instance,
                    })),
                    _ => Err(StorageError::validation(
                        "parentId",
                        "Non-page nodes require a parent",
                    )),
                };
            };
            if node.kind == NodeKind::Page {
                return Err(StorageError::validation("parentId", "Pages must be roots"));
            }
            if !seen.insert(node.id.as_str()) {
                return Err(cycle(&node.id, parent_id));
            }
            let parent = self
                .node(parent_id)
                .ok_or_else(|| missing_parent(&node.id, parent_id))?;
            if !parent.kind.accepts_children() {
                return Err(not_container(&node.id, parent_id, parent.kind.as_str()));
            }
            in_instance |= parent.kind == NodeKind::Instance;
            node = parent;
        }
    }

    /// The authored target and what is below it are no more nodes than its `place` allows, and
    /// none is deeper in the tree than a batch may put it. Expansion only adds nodes, so more than
    /// that would be refused after all of it is resolved.
    fn check_below(&self, id: &str, place: &Place) -> Result<()> {
        let authored = id.split('/').next().unwrap_or(id);
        let mut pending: Vec<_> = self.children(authored).map(|node| (node, 1)).collect();
        let mut count = 1;
        while let Some((node, level)) = pending.pop() {
            if place.depth + level > MAX_TREE_DEPTH {
                return Err(too_deep());
            }
            count += 1;
            if count > place.limit() {
                return Err(place.too_large());
            }
            pending.extend(self.children(&node.id).map(|child| (child, level + 1)));
        }
        Ok(())
    }
}
