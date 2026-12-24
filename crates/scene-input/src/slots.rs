//! Instance slots (Task 59): a master descendant frame with `slot:true` is a slot, and
//! an instance's authored children name one with `slotId`. Expansion places them under
//! the slot's virtual node `<instanceId>/<slotId>`, keeping their authored ids. These
//! helpers decide which children are placed; expansion and validation share them.
use crate::instances::Lookup;
use crate::{Node, NodeKind};
use serde_json::Value;
use std::collections::HashSet;

/// Whether `node` is a slot: a frame marked `slot:true`.
pub fn is_slot(node: &Node) -> bool {
    node.kind == NodeKind::Frame && node.props.get("slot") == Some(&Value::Bool(true))
}

/// The `slotId` an authored node names, if any.
pub fn slot_id(node: &Node) -> Option<&str> {
    node.props.get("slotId").and_then(Value::as_str)
}

/// The master owning slot `slot`: its nearest component ancestor, when `slot` is a slot
/// frame that expansion reaches (no instance between them). Bounded walk.
pub fn slot_master<'n>(node: impl Fn(&str) -> Option<&'n Node>, slot: &str) -> Option<&'n str> {
    let mut current = node(slot).filter(|n| is_slot(n))?;
    for _ in 0..crate::instances::MAX_TREE_DEPTH {
        current = node(current.parent_id.as_deref()?)?;
        if current.kind == NodeKind::Instance {
            return None;
        }
        if current.props.get("component").is_some() {
            return Some(&current.id);
        }
    }
    None
}

/// Whether `child` of `instance` is placed in a slot: its `slotId` names a slot of the
/// instance's master.
pub(crate) fn placed(lookup: &impl Lookup, instance: &Node, child: &Node) -> bool {
    let master = instance.props["componentId"].as_str();
    master.is_some()
        && slot_id(child).and_then(|slot| slot_master(|id| lookup.node(id), slot)) == master
}

/// Every authored node expansion emits as slot content of the `selected` instances: their
/// placed children and those children's subtrees (an instance in it contributing its own
/// placed children only), so the top-level loop skips them and each node appears once.
pub(crate) fn slot_content<'n>(lookup: &'n impl Lookup, selected: &[&Node]) -> HashSet<&'n str> {
    let mut content = HashSet::new();
    let mut pending: Vec<&Node> = Vec::new();
    for &node in selected {
        if node.kind == NodeKind::Instance {
            pending.extend(
                lookup
                    .children(&node.id)
                    .filter(|c| placed(lookup, node, c)),
            );
        }
    }
    while let Some(node) = pending.pop() {
        if !content.insert(node.id.as_str()) {
            continue;
        }
        let children = lookup.children(&node.id);
        match node.kind == NodeKind::Instance {
            true => pending.extend(children.filter(|c| placed(lookup, node, c))),
            false => pending.extend(children),
        }
    }
    content
}
