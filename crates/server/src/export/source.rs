//! Resolve export targets from one authoritative revision, preserving custom fallback.
use super::target::{self, Nodes};
use crate::{
    error::{ApiError, Result},
    jobs::{ExportSpec, Prepared, SceneRequest},
    state::Config,
};
use fagent_storage::{
    read_scope::{ReadScope, ScopedSnapshot},
    Node, NodeKind, SharedSnapshot,
};
use serde_json::Value;

pub(crate) struct Source<'a> {
    shared: &'a SharedSnapshot,
    scoped: Option<ScopedSnapshot<'a>>,
    legacy: Option<(Vec<Node>, Vec<Node>)>,
}

impl<'a> Source<'a> {
    pub fn new(shared: &'a SharedSnapshot, theme: &str) -> Result<Self> {
        let scoped = shared.trusted_scoped()?;
        let legacy = if let Some(scoped) = &scoped {
            // Keep the old global theme error before per-node missing-target errors;
            // a theme check needs no token values or node resolution.
            scoped.check_theme(theme)?;
            None
        } else {
            let resolved = fagent_storage::resolved_expanded_nodes(&shared.snapshot, theme)?;
            let expanded = fagent_storage::instances::expand(&shared.snapshot.nodes)?;
            Some((expanded, resolved))
        };
        Ok(Self {
            shared,
            scoped,
            legacy,
        })
    }

    /// With a view of the whole project whether it is trusted or not: making one validates a
    /// past revision once, where [`Source::new`] resolves all of it.
    pub fn viewed(shared: &'a SharedSnapshot, theme: &str) -> Result<Self> {
        let scoped = shared.scoped()?;
        scoped.check_theme(theme)?;
        Ok(Self {
            shared,
            scoped: Some(scoped),
            legacy: None,
        })
    }

    /// The render of a frame that [`Source::resolve`] gave.
    pub fn prepare(&self, request: SceneRequest, config: &Config) -> Result<Prepared> {
        match &self.scoped {
            Some(scoped) => Prepared::scoped(scoped, request, config, None),
            None => Prepared::shared(self.shared, request, config, None),
        }
    }

    pub fn resolve(
        &self,
        id: &str,
        theme: &str,
        settings: Option<&Value>,
    ) -> Result<(SceneRequest, ExportSpec)> {
        if let Some(scoped) = &self.scoped {
            // A page is always unsupported; expanding it first would only add
            // page-sized work (and could surface an expansion error instead).
            if scoped.node(id).is_some_and(|n| n.kind == NodeKind::Page) {
                return Err(target::page_unsupported());
            }
            let mut nodes = scoped.expand(ReadScope::Target(id), false).map_err(|e| {
                if e.code == "INVALID_REQUEST" {
                    ApiError::new("NODE_NOT_FOUND", "Node does not exist at this revision")
                } else {
                    e.into()
                }
            })?;
            let resolved = scoped.resolve(&mut nodes, theme)?;
            target::resolve(
                &Nodes::new(&nodes.expanded, &resolved),
                &self.shared.snapshot,
                id,
                theme,
                settings,
            )
        } else {
            let (expanded, resolved) = self.legacy.as_ref().unwrap();
            target::resolve(
                &Nodes::new(expanded, resolved),
                &self.shared.snapshot,
                id,
                theme,
                settings,
            )
        }
    }
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
