//! The nodes and styles a batch can have changed the validity of: the closure
//! `Candidate::validate` would find failing on a valid base after the batch.
//!
//! Seeds are the written nodes whose kind, parent or props changed (a sort-key-only
//! renumbering is no seed), the deleted nodes, the users of every changed token (and of
//! the tokens aliasing it, transitively) and of every changed style, style using a changed
//! token or style built on one of those (the colors of a noise, say), and the nodes scoped
//! to a theme no token declares any more.
//!
//! From each member the closure adds the instances of every component master that
//! contains it (in either revision), and, when the member *descends*, its children.
//! A node's checks read its ancestors' resolved `width`, `height`, `layout` and
//! `responsive` entries, their `theme` scope and whether one is a `component` master,
//! and a slot child's `slotId` decides which slot its subtree is placed in (Task 59);
//! nothing reads children. So a
//! member descends when it is new, moved, changed one of those props, uses a changed
//! token inside one of the size props, or names a theme that disappeared. Style values
//! hold only fill or text properties, so style users do not descend.
//!
//! Slot content (Task 59) is also checked where it is placed: each member inside the
//! slot content of an outermost instance that is no member is recorded under that
//! instance in `enclosed`, and only those placed nodes are checked over its expansion.
use super::Batch;
use crate::read_scope::references_of;
use crate::validate::Lookup;
use std::collections::{BTreeMap, BTreeSet};

/// Authored props that descendants consult.
const INHERITED: [&str; 7] = [
    "width",
    "height",
    "layout",
    "responsive",
    "theme",
    "component",
    "slotId",
];
/// Props whose resolved values descendants consult.
const SIZES: [&str; 4] = ["width", "height", "layout", "responsive"];

pub(super) struct Affected {
    /// Ids to recheck, in id order; some may not exist after the batch (deleted).
    pub nodes: BTreeSet<String>,
    /// Styles to recheck under every theme, in id order.
    pub styles: BTreeSet<String>,
    /// Outermost authored instances that are no member, with the members inside their
    /// slot content (after the batch).
    pub enclosed: BTreeMap<String, BTreeSet<String>>,
}

pub(super) fn collect(before: &dyn Lookup, after: &dyn Lookup, batch: &Batch<'_>) -> Affected {
    let mut seeds: Vec<(String, bool)> = Vec::new();
    for id in batch.nodes {
        let Some(new) = after.node(id) else { continue };
        let descend = match before.node(id) {
            None => true,
            Some(old) if old.kind != new.kind || old.parent_id != new.parent_id => true,
            Some(old) if old.props != new.props => INHERITED
                .iter()
                .any(|key| old.props.get(key) != new.props.get(key)),
            Some(_) => continue,
        };
        seeds.push((id.clone(), descend));
    }
    seeds.extend(batch.deleted.iter().map(|id| (id.clone(), false)));
    let tokens = token_closure(before, after, batch.tokens);
    let keys: BTreeSet<String> = tokens.iter().map(|t| format!("token:{t}")).collect();
    let styles = style_closure(after, batch.styles, &keys);
    for key in &keys {
        for id in after.referencing(key) {
            let props = after.node(id).map(|n| &n.props);
            let sized = SIZES.iter().any(|size| {
                let value = props.and_then(|p| p.get(size));
                value.is_some_and(|v| references_of(v).contains(key))
            });
            seeds.push((id.to_owned(), sized));
        }
    }
    for style in &styles {
        let users = after.referencing(&format!("style:{style}"));
        seeds.extend(users.into_iter().map(|id| (id.to_owned(), false)));
    }
    let declared: BTreeSet<&str> = after.declared_themes().into_iter().collect();
    for name in before.declared_themes() {
        if !declared.contains(name) {
            let scoped = after.referencing(&format!("theme:{name}"));
            seeds.extend(scoped.into_iter().map(|id| (id.to_owned(), true)));
        }
    }
    let nodes = closure(before, after, seeds);
    let mut enclosed: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for id in &nodes {
        if let Some(outer) = outermost_instance(after, id).filter(|o| !nodes.contains(*o)) {
            enclosed
                .entry(outer.to_owned())
                .or_default()
                .insert(id.clone());
        }
    }
    Affected {
        nodes,
        styles,
        enclosed,
    }
}

/// The outermost authored instance among the ancestors of `id` (bounded walk).
fn outermost_instance<'a>(view: &'a dyn Lookup, id: &str) -> Option<&'a str> {
    let mut current = view
        .node(id)?
        .parent_id
        .as_deref()
        .and_then(|p| view.node(p));
    let mut outer = None;
    for _ in 0..128 {
        let Some(node) = current else { break };
        if node.kind == crate::NodeKind::Instance {
            outer = Some(node.id.as_str());
        }
        current = node.parent_id.as_deref().and_then(|id| view.node(id));
    }
    outer
}

/// The changed tokens and every token aliasing one of them, transitively.
fn token_closure(before: &dyn Lookup, after: &dyn Lookup, changed: &[String]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut pending = changed.to_vec();
    while let Some(token) = pending.pop() {
        if out.contains(&token) {
            continue;
        }
        for view in [before, after] {
            pending.extend(view.aliasers(&token).into_iter().map(str::to_owned));
        }
        out.insert(token);
    }
    out
}

/// The changed styles, those using one of `tokens` (reference keys), and every style built
/// on one of them, transitively.
fn style_closure(
    after: &dyn Lookup,
    changed: &[String],
    tokens: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = changed.iter().cloned().collect();
    if out.is_empty() && tokens.is_empty() {
        return out;
    }
    let uses = after.styles().map(|s| (&s.id, references_of(&s.value)));
    let mut rest: Vec<_> = uses.filter(|(_, keys)| !keys.is_empty()).collect();
    let mut found = tokens.clone();
    found.extend(changed.iter().map(|id| format!("style:{id}")));
    // Each round has the users of what the last one found; a style is found once.
    while !found.is_empty() {
        let (users, others): (Vec<_>, Vec<_>) = rest
            .into_iter()
            .partition(|(_, keys)| !keys.is_disjoint(&found));
        rest = others;
        found = users.iter().map(|(id, _)| format!("style:{id}")).collect();
        out.extend(users.into_iter().map(|(id, _)| id.clone()));
    }
    out
}

fn closure(
    before: &dyn Lookup,
    after: &dyn Lookup,
    seeds: Vec<(String, bool)>,
) -> BTreeSet<String> {
    // Id -> whether it was processed as descending.
    let mut seen: BTreeMap<String, bool> = BTreeMap::new();
    // Masters whose users (both revisions) are already queued: every descendant of a
    // master reaches it, and its users need queuing once.
    let mut expanded: BTreeSet<String> = BTreeSet::new();
    let mut pending = seeds;
    while let Some((id, descend)) = pending.pop() {
        if seen.get(&id).is_some_and(|&done| done || !descend) {
            continue;
        }
        for view in [before, after] {
            if descend {
                let children = view.children(&id);
                pending.extend(children.into_iter().map(|c| (c.id.clone(), true)));
            }
            for master in component_ancestors(view, &id) {
                if expanded.contains(master) {
                    continue;
                }
                expanded.insert(master.to_owned());
                for users in [before, after] {
                    let ids = users.component_users(master);
                    pending.extend(ids.into_iter().map(|u| (u.to_owned(), false)));
                }
            }
        }
        seen.insert(id, descend);
    }
    seen.into_keys().collect()
}

/// `id` and its ancestors that are component masters, nearest first (bounded walk).
pub(super) fn component_ancestors<'a>(view: &'a dyn Lookup, id: &str) -> Vec<&'a str> {
    let mut current = view.node(id);
    let mut masters = Vec::new();
    for _ in 0..128 {
        let Some(node) = current else { break };
        if node.props.get("component").is_some() {
            masters.push(node.id.as_str());
        }
        current = node.parent_id.as_deref().and_then(|id| view.node(id));
    }
    masters
}
