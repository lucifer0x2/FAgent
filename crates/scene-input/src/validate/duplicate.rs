//! `duplicate_subtree`: copies a node and its descendants under new ids `prefix + id`.
//!
//! One planner for every engine. It reads the state before the operation through
//! [`Lookup`] and returns the copies in pre-order; `Candidate` and the node-memory
//! engine apply each through their own `create_node` path, so ids, parents, depth,
//! props and placement are checked exactly as for `create_node`. The descendant list is
//! taken before any write, so a destination inside the source subtree copies it once.
//!
//! Inside the copy, `links[].to`, the `nodeId` of patterns and `animations[].triggerNodeId` naming a node of the
//! source subtree point at its copy; other references are kept (an outside trigger only
//! where it is still an ancestor of the copy, else the plan fails). `flowStart` is dropped
//! (flow names are unique) and notes are not copied. A copied master is a new master
//! with the same name; instances keep `componentId` and `overrides`.
use super::{structural, Lookup};
use crate::{error::*, model::*};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
#[path = "duplicate_tests.rs"]
mod tests;

/// Nodes one `duplicate_subtree` operation copies at most.
pub const MAX_DUPLICATE_NODES: usize = 10_000;
/// Longest prefix: a new id still needs one character of the original.
pub const MAX_DUPLICATE_PREFIX: usize = 127;
const MAX_ID: usize = 128;

/// One node to create, in the order the engines create them.
#[derive(Debug, Clone, PartialEq)]
pub struct DuplicateCopy {
    pub id: String,
    pub kind: NodeKind,
    pub parent_id: Option<String>,
    pub props: Value,
    /// The copy root's sibling index; `None` (append) for descendants.
    pub index: Option<usize>,
}

/// The copies of one operation and the original id -> new id map.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DuplicatePlan {
    pub copies: Vec<DuplicateCopy>,
    pub id_map: BTreeMap<String, String>,
}

/// Plans `duplicate_subtree {id, prefix, parentId?, index?}` on the pre-operation state.
/// Virtual ids are the caller's check (`instance_write_guard`), made before this.
///
/// Without `parentId` (or with the source's own parent) and without `index` the copy
/// goes right after the source; under another parent without `index` it is appended.
/// `max_nodes` is the engine's project node cap: the copies must fit under it now, so a
/// batch of large copies stops at the first one that overflows.
pub fn plan_duplicate(
    lookup: &dyn Lookup,
    id: &str,
    prefix: &str,
    parent_id: Option<&str>,
    index: Option<usize>,
    max_nodes: usize,
) -> Result<DuplicatePlan> {
    check_prefix(prefix)?;
    let source = lookup
        .node(id)
        .ok_or_else(|| structural::missing_node(id))?;
    let nodes = preorder(lookup, source);
    let count = nodes.len();
    if count > MAX_DUPLICATE_NODES {
        let message = format!(
            "Subtree has {count} nodes; duplicate_subtree copies at most {MAX_DUPLICATE_NODES}"
        );
        return Err(on(StorageError::validation("id", &message), id));
    }
    if lookup.node_count() + count > max_nodes {
        let message = format!("Project exceeds {max_nodes} authored nodes");
        return Err(StorageError::validation("nodes", &message));
    }
    let mut id_map = BTreeMap::new();
    for node in &nodes {
        let new = format!("{prefix}{}", node.id);
        if new.len() > MAX_ID {
            let message = format!(
                "Copy id `{new}` of `{}` has {} characters; ids take at most {MAX_ID}, so use a shorter prefix",
                node.id,
                new.len()
            );
            return Err(on(StorageError::validation("prefix", &message), &node.id));
        }
        if lookup.node(&new).is_some() {
            let mut error = structural::duplicate_node(&new);
            error.field = Some("prefix".into());
            return Err(error);
        }
        if lookup.note(&new).is_some() {
            let message = format!(
                "Copy id `{new}` of `{}` already belongs to a note; use another prefix",
                node.id
            );
            return Err(on(StorageError::validation("prefix", &message), &new));
        }
        id_map.insert(node.id.clone(), new);
    }
    let parent = parent_id
        .map(str::to_owned)
        .or_else(|| source.parent_id.clone());
    if let Some(parent) = parent.as_deref() {
        check_outside_triggers(lookup, &nodes, &id_map, parent)?;
    }
    let beside = parent_id.is_none() || parent_id == source.parent_id.as_deref();
    let index = index.or_else(|| beside.then(|| position(lookup, source) + 1));
    let copies = nodes
        .iter()
        .enumerate()
        .map(|(i, node)| DuplicateCopy {
            id: id_map[&node.id].clone(),
            kind: node.kind.clone(),
            parent_id: match i {
                0 => parent.clone(),
                _ => node.parent_id.as_ref().map(|p| id_map[p].clone()),
            },
            props: copy_props(lookup, node, &id_map),
            index: if i == 0 { index } else { None },
        })
        .collect();
    Ok(DuplicatePlan { copies, id_map })
}

/// 1–127 ASCII letters, digits, underscores or hyphens.
fn check_prefix(prefix: &str) -> Result<()> {
    let valid = !prefix.is_empty()
        && prefix.len() <= MAX_DUPLICATE_PREFIX
        && prefix
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-');
    match valid {
        true => Ok(()),
        false => Err(StorageError::validation(
            "prefix",
            "prefix must contain 1–127 ASCII letters, digits, underscores or hyphens",
        )),
    }
}

fn on(mut error: StorageError, id: &str) -> StorageError {
    error.node_context().node_id = Some(id.into());
    error
}

/// The source and its descendants, each parent before its children, siblings in order.
fn preorder<'a>(lookup: &'a dyn Lookup, source: &'a Node) -> Vec<&'a Node> {
    let mut out = Vec::new();
    let mut pending = vec![source];
    while let Some(node) = pending.pop() {
        out.push(node);
        pending.extend(lookup.children(&node.id).into_iter().rev());
    }
    out
}

/// The source's index among its siblings (pages when it has no parent).
fn position(lookup: &dyn Lookup, source: &Node) -> usize {
    let siblings = match source.parent_id.as_deref() {
        Some(parent) => lookup.children(parent),
        None => lookup.pages(),
    };
    let found = siblings.iter().position(|n| n.id == source.id);
    found.unwrap_or(siblings.len())
}

/// An `animations[].triggerNodeId` outside the source subtree is kept, so its target
/// must still be a strict ancestor of the copy: the destination `parent` or one of its
/// ancestors. A missing `parent` is left to `create_node`'s parent check.
fn check_outside_triggers(
    lookup: &dyn Lookup,
    nodes: &[&Node],
    id_map: &BTreeMap<String, String>,
    parent: &str,
) -> Result<()> {
    if lookup.node(parent).is_none() {
        return Ok(());
    }
    let mut above = BTreeSet::new();
    let mut next = Some(parent);
    while let Some(id) = next.filter(|id| above.insert(*id)) {
        next = lookup.node(id).and_then(|n| n.parent_id.as_deref());
    }
    for node in nodes {
        let animations = node.props.get("animations").and_then(Value::as_array);
        for (i, animation) in animations.into_iter().flatten().enumerate() {
            let trigger = animation.get("triggerNodeId").and_then(Value::as_str);
            let Some(trigger) = trigger.filter(|t| !id_map.contains_key(*t)) else {
                continue;
            };
            if !above.contains(trigger) {
                let message = format!(
                    "Copy `{}` of `{}` keeps animations[{i}].triggerNodeId `{trigger}`, which is not an ancestor of `{parent}`; place the copy inside `{trigger}` or remove the trigger first",
                    id_map[&node.id], node.id
                );
                return Err(on(StorageError::validation("parentId", &message), &node.id));
            }
        }
    }
    Ok(())
}

/// The props of a copy: references into the source subtree remapped, `flowStart` dropped.
fn copy_props(lookup: &dyn Lookup, node: &Node, id_map: &BTreeMap<String, String>) -> Value {
    let mut props = node.props.clone();
    crate::patterns::rename_at(&mut props, &|target, named| {
        let new = id_map.get(named)?;
        // To an instance a node of its component is its own copy of that.
        let own = masters(lookup, node, target).any(|master| is_within(lookup, named, master));
        (!own).then(|| new.clone())
    });
    let Some(object) = props.as_object_mut() else {
        return props;
    };
    object.remove("flowStart");
    for (list, key) in [("links", "to"), ("animations", "triggerNodeId")] {
        let items = object.get_mut(list).and_then(Value::as_array_mut);
        for item in items.into_iter().flatten() {
            let target = item.get(key).and_then(Value::as_str);
            if let Some(new) = target.and_then(|t| id_map.get(t)).cloned() {
                item[key] = Value::String(new);
            }
        }
    }
    props
}

/// The components that node `target` below `instance` is in a copy of (`btn/label`: that of `instance`
/// and that of `btn`), itself in one for `""`. None for a node that is no instance.
fn masters<'a>(
    lookup: &'a dyn Lookup,
    instance: &'a Node,
    target: &'a str,
) -> impl Iterator<Item = &'a str> {
    let on_the_way = target.split('/').filter_map(|id| lookup.node(id));
    let instances = std::iter::once(instance).chain(on_the_way);
    instances.filter_map(|node| node.props.get("componentId")?.as_str())
}

/// Whether `id` is a node below `around`.
fn is_within(lookup: &dyn Lookup, id: &str, around: &str) -> bool {
    let parent = |id: &str| lookup.node(id)?.parent_id.as_deref();
    std::iter::successors(parent(id), |id| parent(id))
        .take(crate::instances::MAX_TREE_DEPTH)
        .any(|id| id == around)
}
