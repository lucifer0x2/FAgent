//! The slot pass (Task 59): members inside the slot content of an unchanged outermost
//! instance are checked where they are placed, over a pruned expansion of that instance.
//! It keeps only the way down to each member (the slot content holding it and each slot
//! frame up to its master) and expands member instances whole, so a stored defect
//! elsewhere in the instance (another slot child, a master branch) cannot reject a batch
//! that does not reach it, as on a base admitted although invalid.
use super::{expand::expand_pruned, facts};
use crate::bench_phase::count;
use crate::instances::{Prune, MAX_TREE_DEPTH};
use crate::validate::instance_checks::check_expanded;
use crate::validate::Lookup;
use crate::{Node, NodeKind, Result};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Checks every recorded member where it is placed; `room` bounds each expansion.
pub(super) fn check(
    after: &dyn Lookup,
    enclosed: &BTreeMap<String, BTreeSet<String>>,
    themes: &BTreeSet<String>,
    (room, max_nodes): (usize, usize),
) -> Result<()> {
    for (id, members) in enclosed {
        let Some(node) = after.node(id) else { continue };
        // Without a component master nothing is placed in a slot: nothing to check here.
        let master = node.props["componentId"]
            .as_str()
            .and_then(|m| after.node(m));
        if !master.is_some_and(|m| m.kind == NodeKind::Frame && m.props.get("component").is_some())
        {
            continue;
        }
        let prune = prune(after, id, members);
        let expanded =
            expand_pruned(after, node, room, &prune).map_err(|e| match e.code.as_str() {
                "INSTANCE_LIMIT" => facts::over_limit(max_nodes),
                _ => e,
            })?;
        check_members(after, expanded, members, themes)?;
    }
    Ok(())
}

/// What the pruned expansion of `instance` keeps for `members`: every authored node from
/// a member up to `instance`, each slot frame such a node is placed in with its master
/// ancestors below the master, and the member instances, expanded whole. Bounded walks.
fn prune(after: &dyn Lookup, instance: &str, members: &BTreeSet<String>) -> Prune {
    let mut keep = Prune {
        path: HashSet::new(),
        whole: HashSet::new(),
    };
    for member in members {
        if after
            .node(member)
            .is_some_and(|n| n.kind == NodeKind::Instance)
        {
            keep.whole.insert(member.clone());
        }
        let mut current = after.node(member);
        for _ in 0..MAX_TREE_DEPTH {
            let Some(node) = current.filter(|n| n.id != instance) else {
                break;
            };
            keep.path.insert(node.id.clone());
            let parent = node.parent_id.as_deref().and_then(|id| after.node(id));
            if parent.is_some_and(|p| p.kind == NodeKind::Instance) {
                slot_path(after, node, &mut keep.path);
            }
            current = parent;
        }
    }
    keep
}

/// The slot frame `node` names and its ancestors below their component master.
fn slot_path(after: &dyn Lookup, node: &Node, path: &mut HashSet<String>) {
    let mut frame = crate::slots::slot_id(node).and_then(|id| after.node(id));
    for _ in 0..MAX_TREE_DEPTH {
        let Some(current) = frame else { break };
        if current.kind == NodeKind::Instance || current.props.get("component").is_some() {
            break;
        }
        path.insert(current.id.clone());
        frame = current.parent_id.as_deref().and_then(|id| after.node(id));
    }
}

/// The placed checks of `members` inside an unchanged instance's slot content: each
/// member, and every placed descendant of a member instance (its virtual nodes and slot
/// content move with it). Counted as `delta.slots.checked`.
fn check_members(
    after: &dyn Lookup,
    expanded: Vec<Node>,
    members: &BTreeSet<String>,
    themes: &BTreeSet<String>,
) -> Result<()> {
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    for node in &expanded {
        if let Some(parent) = node.parent_id.as_deref() {
            children.entry(parent).or_default().push(&node.id);
        }
    }
    let instances = members
        .iter()
        .filter(|id| after.node(id).is_some_and(|n| n.kind == NodeKind::Instance));
    let mut checked: BTreeSet<&str> = BTreeSet::new();
    let mut pending: Vec<&str> = instances.map(String::as_str).collect();
    while let Some(id) = pending.pop() {
        if checked.insert(id) {
            pending.extend(children.get(id).into_iter().flatten());
        }
    }
    checked.extend(members.iter().map(String::as_str));
    let order: Vec<String> = expanded
        .iter()
        .filter(|n| checked.contains(n.id.as_str()))
        .map(|n| n.id.clone())
        .collect();
    count("delta.slots.checked", order.len());
    let placed: BTreeMap<String, Node> = expanded.into_iter().map(|n| (n.id.clone(), n)).collect();
    check_expanded(after, &placed, order.iter().map(|id| &placed[id]), themes)
}
