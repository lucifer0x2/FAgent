//! Component graph, override shape and authored/virtual write boundaries.
use super::indexed_lookup::IndexedCandidate;
use super::instance_checks::{check_expanded, check_instance_node};
use super::Candidate;
use crate::{instances::expand_placed, *};
use std::collections::{BTreeMap, BTreeSet};

impl Candidate {
    /// Component graph, expansion and instance checks of every node; nothing to
    /// check when no instance, master or slot key exists. Ends early once `go_on` is false.
    pub(super) fn validate_instances(
        &self,
        themes: &BTreeSet<String>,
        go_on: &dyn Fn() -> bool,
    ) -> Result<()> {
        if !go_on()
            || !self.nodes.values().any(|n| {
                n.kind == NodeKind::Instance
                    || ["component", "slot", "slotId"]
                        .iter()
                        .any(|key| n.props.get(key).is_some())
            })
        {
            return Ok(());
        }
        let has_instances = self.nodes.values().any(|n| n.kind == NodeKind::Instance);
        self.instance_graph()?;
        let (expanded, content) = crate::bench_phase::time("validate.instances.expand", || {
            expand_placed(&self.nodes.values().cloned().collect::<Vec<_>>())
        })?;
        let order: Vec<_> = expanded.iter().map(|node| node.id.clone()).collect();
        let placed: BTreeMap<_, _> = expanded.into_iter().map(|n| (n.id.clone(), n)).collect();
        // Slot checks ask for the children of every instance: one index, not a scan each.
        let lookup = IndexedCandidate::new(self);
        for node in self.nodes.values().take_while(|_| go_on()) {
            check_instance_node(&lookup, node, &placed, themes)?;
        }
        if has_instances {
            // The bounded expander rejects direct/indirect cycles and depth explosions.
            // Preserve the expander's authored-ID/depth-first order, rather than
            // BTreeMap's virtual-ID order, for failure precedence. Slot content is
            // checked where it is placed.
            let order: Vec<&Node> = order
                .iter()
                .map(|id| &placed[id])
                .filter(|n| {
                    n.id.contains('/')
                        || content.contains(&n.id)
                        || self
                            .nodes
                            .get(&n.id)
                            .is_some_and(|n| n.kind == NodeKind::Instance)
                })
                .collect();
            let order = order.into_iter().take_while(|_| go_on());
            check_expanded(&lookup, &placed, order, themes)?;
        }
        Ok(())
    }

    pub(super) fn instance_write_guard(&self, op: &Operation) -> Result<()> {
        let parent = match op {
            Operation::CreateNode { parent_id, .. }
            | Operation::DuplicateSubtree { parent_id, .. } => parent_id.as_deref(),
            Operation::ReparentNode { parent_id, .. } => Some(parent_id.as_str()),
            _ => None,
        };
        let id = match op {
            Operation::CreateNode { id, .. }
            | Operation::UpdateNode { id, .. }
            | Operation::ReparentNode { id, .. }
            | Operation::ReorderNode { id, .. }
            | Operation::DeleteSubtree { id }
            | Operation::DuplicateSubtree { id, .. } => id,
            _ => return Ok(()),
        };
        if let Some((instance, _)) = id
            .split_once('/')
            .or_else(|| parent.and_then(|id| id.split_once('/')))
        {
            return Err(StorageError::new(
                "INSTANCE_CHILD_READONLY",
                &format!("Virtual children are read-only; update_node {instance} props.overrides, or fill a slot: create_node parentId {instance} with props.slotId"),
            ));
        }
        Ok(())
    }
    pub(super) fn component_delete_guard(&self, remove: &BTreeSet<String>) -> Result<()> {
        let users: Vec<_> = self
            .nodes
            .values()
            .filter(|n| {
                !remove.contains(&n.id)
                    && n.kind == NodeKind::Instance
                    && n.props["componentId"]
                        .as_str()
                        .is_some_and(|id| remove.contains(id))
            })
            .map(|n| n.id.clone())
            .collect();
        if !users.is_empty() {
            let mut error = StorageError::new(
                "COMPONENT_IN_USE",
                "Delete dependent instances before deleting their component",
            );
            error.node_context().instance_ids = Some(users.iter().take(20).cloned().collect());
            error.node_context().count = Some(users.len());
            return Err(error);
        }
        Ok(())
    }
}
