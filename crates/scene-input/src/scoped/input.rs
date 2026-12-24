//! Scene preparation shares the same frame contract and budgets as full input.
use super::{ReadScope, ScopedNodes, ScopedSnapshot};
use crate::validate::structural::{cycle, missing_parent, not_container};
use crate::{
    check_viewport, frame_input, NodeKind, ResolvedNodes, Result, SceneOptions, StorageError,
    MAX_NODES,
};
use serde_json::Value;
use std::collections::BTreeSet;

#[cfg(test)]
#[path = "frame_tests.rs"]
mod tests;

/// Ancestors full validation allows above a node (`Tree exceeds maximum depth 128`).
const MAX_ANCESTRY: usize = 128;

impl<'a> ScopedSnapshot<'a> {
    pub fn make_input_with_scale(&self, options: &SceneOptions, scale: f64) -> Result<Value> {
        self.prepare_input_with_scale(options, scale)
            .map(|(input, _)| input)
    }

    /// Prepare exact scene bytes and retain their authored dependency closure for
    /// indexed note intent. The caller can drop the closure before queue admission.
    pub fn prepare_input_with_scale(
        &self,
        options: &SceneOptions,
        scale: f64,
    ) -> Result<(Value, ScopedNodes<'a>)> {
        check_viewport(options.width, options.height, scale)?;
        // Requested theme errors precede frame lookup, as on the full path.
        self.check_theme(&options.theme)?;
        let mut nodes = self
            .expand(ReadScope::Target(&options.frame_id), false)
            .map_err(frame_error)?;
        let resolved = ResolvedNodes::from_nodes(self.resolve(&mut nodes, &options.theme)?);
        Ok((frame_input(self.snapshot, &resolved, options)?, nodes))
    }

    /// One frame's closure resolved for `theme`: what [`frame_input`] and
    /// `frame_content_basis` read for that frame, without expanding or resolving the rest
    /// of the project. Callers check the viewport budget first, as on the full path.
    ///
    /// For snapshots whose whole-project validation is not repeated (the browser engines):
    /// the node cap and the frame's own ancestry are checked here, so corrupt stored rows
    /// (a missing parent, a cycle) fail this frame with full validation's error instead of
    /// drawing it. Property-level validity stays with the server's commit checks.
    pub fn resolve_frame(&self, frame_id: &str, theme: &str) -> Result<ResolvedNodes> {
        if self.node_count() > MAX_NODES {
            let message = format!("Project exceeds {MAX_NODES} authored nodes");
            return Err(StorageError::validation("nodes", &message));
        }
        self.check_theme(theme)?;
        // Ancestry first: expansion would meet a cycle only as its depth limit.
        self.check_ancestry(frame_id)?;
        let scope = ReadScope::Target(frame_id);
        let (expanded, _) = self.expand_nodes(scope).map_err(frame_error)?;
        let resolved = self.resources()?.resolve(&expanded, theme)?;
        Ok(ResolvedNodes::from_nodes(resolved))
    }

    /// The authored target's parent chain reaches a page root through existing containers,
    /// without a cycle and within the depth limit. Every descendant's chain passes through
    /// the target (one parent per node), so this also rules out cycles below it.
    fn check_ancestry(&self, id: &str) -> Result<()> {
        let authored = id.split('/').next().unwrap_or(id);
        let Some(mut node) = self.node(authored) else {
            return Ok(());
        };
        let mut seen = BTreeSet::new();
        loop {
            if seen.len() > MAX_ANCESTRY {
                let message = "Tree exceeds maximum depth 128";
                return Err(StorageError::validation("parentId", message));
            }
            let Some(parent_id) = node.parent_id.as_deref() else {
                return match node.kind {
                    NodeKind::Page => Ok(()),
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
            node = parent;
        }
    }
}

fn frame_error(error: StorageError) -> StorageError {
    if error.code == "INVALID_REQUEST" {
        StorageError::new("INVALID_REQUEST", "frameId must identify a frame")
    } else {
        error
    }
}
