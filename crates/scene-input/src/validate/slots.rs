//! Slot rules (Task 59) of one authored node, run by `check_instance_node` at the end of
//! a batch in full validation and in the delta rules:
//!
//! - a `slot` is `true` on an empty frame inside a component master, never on its root;
//! - a node with `slotId` is the child of an instance, and every child of an instance
//!   names a slot of that instance's master;
//! - no component master lies inside slot content;
//! - an instance inside a master has no children (slot content of nested instances is
//!   not supported yet);
//! - an instance of a vector has no slots, so no children;
//! - an instance rechecks its children, so a master edit that deletes or unmarks a
//!   filled slot fails that commit naming the child.
use super::{instance_checks::in_component, override_targets::master_of, Lookup};
use crate::slots::{is_slot, slot_id, slot_master};
use crate::{Node, NodeKind, Result, StorageError};
use serde_json::Value;

#[cfg(test)]
#[path = "slots_tests.rs"]
mod tests;

pub(super) fn check_slots(lookup: &dyn Lookup, node: &Node) -> Result<()> {
    if node.props.get("component").is_some() {
        if let Some(instance) = enclosing_instance(lookup, node) {
            let message = format!(
                "A component master cannot be inside the slot content of instance `{instance}`; define it outside instances and place an instance of it"
            );
            return Err(error(node, "props.component", &message));
        }
    }
    check_marker(lookup, node)?;
    check_placement(lookup, node)?;
    if node.kind == NodeKind::Instance {
        for child in lookup.children(&node.id) {
            check_placement(lookup, child)?;
        }
    }
    Ok(())
}

fn error(node: &Node, field: &str, message: &str) -> StorageError {
    StorageError::validation(field, message).on_node(&node.id, node.kind.as_str())
}

/// The `slot` marker, and a slot frame gaining a child.
fn check_marker(lookup: &dyn Lookup, node: &Node) -> Result<()> {
    let parent = node.parent_id.as_deref().and_then(|id| lookup.node(id));
    if let Some(slot) = parent.filter(|p| is_slot(p)) {
        let message = format!(
            "Slot `{}` must stay empty in its master; instances fill it with children that set slotId",
            slot.id
        );
        return Err(error(slot, "props.slot", &message));
    }
    let Some(value) = node.props.get("slot") else {
        return Ok(());
    };
    let message = if value != &Value::Bool(true) {
        "slot must be true; delete the key to unmark a slot"
    } else if node.props.get("component").is_some() {
        "A master root cannot be a slot; mark an empty frame inside it"
    } else if !parent.is_some_and(|p| in_component(lookup, &p.id)) {
        "A slot must be a frame inside a component master"
    } else if !lookup.children(&node.id).is_empty() {
        "A slot must be empty in its master; instances fill it with children that set slotId"
    } else {
        return Ok(());
    };
    Err(error(node, "props.slot", message))
}

/// `slotId` on `node`, against its parent.
fn check_placement(lookup: &dyn Lookup, node: &Node) -> Result<()> {
    let parent = node.parent_id.as_deref().and_then(|id| lookup.node(id));
    let Some(instance) = parent.filter(|p| p.kind == NodeKind::Instance) else {
        if node.props.get("slotId").is_none() {
            return Ok(());
        }
        let message = format!(
            "slotId places a child of an instance; parent `{}` is no instance",
            node.parent_id.as_deref().unwrap_or_default()
        );
        return Err(error(node, "props.slotId", &message));
    };
    if in_component(lookup, &instance.id) {
        let message = format!(
            "Instance `{}` lies inside a component master; slot content of nested instances is not supported yet",
            instance.id
        );
        return Err(error(node, "parentId", &message));
    }
    // A missing master fails the instance's own `componentId` check.
    let Some(master) = master_of(lookup, instance) else {
        return Ok(());
    };
    if master.kind == NodeKind::Vector {
        let message = format!(
            "Instance `{}` takes no children: its master `{}` is a vector, which has no slots",
            instance.id, master.id
        );
        return Err(error(node, "parentId", &message));
    }
    let slot = slot_id(node);
    if slot.is_some_and(|slot| slot_master(|id| lookup.node(id), slot) == Some(&master.id)) {
        return Ok(());
    }
    let slots = master_slots(lookup, &master.id);
    let listed = match slots.is_empty() {
        true => format!(
            "master `{}` has no slot (mark an empty frame slot:true)",
            master.id
        ),
        false => format!("slots of master `{}`: {}", master.id, slots.join(", ")),
    };
    let message = match slot {
        None => format!(
            "Children of instance `{}` need slotId; {listed}",
            instance.id
        ),
        Some(slot) => format!("`{slot}` is not a slot of the instance's master; {listed}"),
    };
    let mut e = error(node, "props.slotId", &message);
    let closest = slot.and_then(|slot| crate::suggest_among(slot, slots.iter().copied()));
    e.node_context().suggestion = closest.or(slots.first().copied()).map(Into::into);
    Err(e)
}

/// The slots of `master`, sorted.
pub(super) fn master_slots<'a>(lookup: &'a dyn Lookup, master: &str) -> Vec<&'a str> {
    let mut slots: Vec<&str> = lookup
        .descendants(master)
        .into_iter()
        .filter(|id| slot_master(|id| lookup.node(id), id) == Some(master))
        .collect();
    slots.sort_unstable();
    slots
}

/// The nearest authored instance among the ancestors of `node` (bounded walk).
fn enclosing_instance<'a>(lookup: &'a dyn Lookup, node: &Node) -> Option<&'a str> {
    let mut current = node.parent_id.as_deref().and_then(|id| lookup.node(id));
    for _ in 0..128 {
        let parent = current?;
        if parent.kind == NodeKind::Instance {
            return Some(&parent.id);
        }
        current = parent.parent_id.as_deref().and_then(|id| lookup.node(id));
    }
    None
}
