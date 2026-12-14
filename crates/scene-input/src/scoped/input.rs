//! Scene preparation shares the same frame contract and budgets as full input.
use super::{ReadScope, ScopedNodes, ScopedSnapshot};
use crate::{check_viewport, frame_input, ResolvedNodes, Result, SceneOptions, StorageError};
use serde_json::Value;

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
        let (resolved, nodes) = self.resolve_target(&options.frame_id, &options.theme)?;
        Ok((frame_input(self.snapshot, &resolved, options)?, nodes))
    }

    /// One frame's closure resolved for `theme`: what [`frame_input`] and
    /// `frame_content_basis` read for that frame, without expanding or resolving the
    /// rest of the project. Callers check the viewport budget first, as on the full path.
    pub fn resolve_frame(&self, frame_id: &str, theme: &str) -> Result<ResolvedNodes> {
        self.resolve_target(frame_id, theme)
            .map(|(resolved, _)| resolved)
    }

    fn resolve_target(&self, id: &str, theme: &str) -> Result<(ResolvedNodes, ScopedNodes<'a>)> {
        // Requested theme errors precede frame lookup, as on the full path.
        self.check_theme(theme)?;
        let mut nodes = self.expand(ReadScope::Target(id), false).map_err(|error| {
            if error.code == "INVALID_REQUEST" {
                StorageError::new("INVALID_REQUEST", "frameId must identify a frame")
            } else {
                error
            }
        })?;
        let resolved = ResolvedNodes::from_nodes(self.resolve(&mut nodes, theme)?);
        Ok((resolved, nodes))
    }
}
