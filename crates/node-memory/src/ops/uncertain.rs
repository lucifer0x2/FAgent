//! What is unknown after some operations of a batch were skipped: everything they would have
//! written, and everything that depends on it. The rules err towards "uncertain": a missed
//! report costs a caller one more attempt, a false one sends it after a fault that is none.
use crate::store::{Key, Store};
use fagent_scene_input::validate::{alias_targets, reference_keys};
use fagent_scene_input::{Operation, StorageError};
use serde_json::Value;
use std::collections::HashSet;

/// Stands for the parent of the pages in `inside`.
const PROJECT: &str = "";

#[derive(Default)]
pub(super) struct Uncertain {
    /// Nodes that may or may not exist, or whose props, place or children may differ.
    nodes: HashSet<String>,
    /// Nodes (or `PROJECT`) with an uncertain descendant: their child count and, for a
    /// component, what its instances show.
    inside: HashSet<String>,
    /// Prefixes of skipped `duplicate_subtree` operations: any ID starting with one.
    prefixes: Vec<String>,
    /// `reference_keys` of skipped tokens and styles, and of everything reported missing.
    references: HashSet<String>,
    notes: HashSet<String>,
    /// A token write was skipped: themes and alias paths may differ.
    tokens: bool,
}

impl Uncertain {
    fn id(&self, id: &str) -> bool {
        self.nodes.contains(id) || self.prefixes.iter().any(|p| id.starts_with(p.as_str()))
    }

    /// Node `id` or one of its ancestors is uncertain. For a virtual node (`card/title`)
    /// the instance counts.
    pub(super) fn node(&self, store: &Store, id: &str) -> bool {
        let id = id.split('/').next().unwrap_or(id);
        self.id(id) || chain(store, id).any(|key| self.id(&store.node(key).id))
    }

    /// `key` itself names something uncertain or already reported missing.
    pub(super) fn reference(&self, key: &str) -> bool {
        let node = key
            .strip_prefix("component:")
            .or_else(|| key.strip_prefix("node:"));
        self.references.contains(key) || node.is_some_and(|id| self.id(id))
    }

    /// Anything `value` refers to, directly or through styles, aliases and masters.
    fn references(&self, store: &Store, value: &Value) -> bool {
        let mut seen = HashSet::new();
        let mut pending: Vec<String> = reference_keys(value).into_iter().collect();
        while let Some(key) = pending.pop() {
            // Masters may refer to each other in a rejected batch.
            if !seen.insert(key.clone()) {
                continue;
            }
            if self.reference(&key) {
                return true;
            }
            let (kind, id) = key.split_once(':').unwrap_or((&key, ""));
            match kind {
                "theme" if self.tokens => return true,
                "token" => {
                    let aliases = store.res.tokens.get(id).map(alias_targets);
                    let aliases = aliases.unwrap_or_default().into_iter();
                    pending.extend(aliases.map(|t| format!("token:{t}")));
                }
                "style" => {
                    let style = store.res.styles.get(id);
                    pending.extend(style.map(|s| reference_keys(&s.value)).unwrap_or_default());
                }
                "component" if self.inside.contains(id) => return true,
                "component" => {
                    let master = store.get(id).map(|slot| reference_keys(&slot.node.props));
                    pending.extend(master.unwrap_or_default());
                }
                _ => {}
            }
        }
        false
    }

    /// Node `id`, its ancestors, or anything their props refer to: all a node's own checks
    /// read.
    fn context(&self, store: &Store, id: &str) -> bool {
        self.node(store, id)
            || chain(store, id).any(|key| self.references(store, &store.node(key).props))
    }

    /// Whether `error`, met by `op` on `store` (as it was before `op`), may be a
    /// consequence of a skipped operation.
    pub(super) fn caused(&self, store: &Store, op: &Operation, error: &StorageError) -> bool {
        let field = error.field.as_deref().unwrap_or_default();
        let context = error.node.as_deref();
        if let Some(key) = context.and_then(|c| c.missing.as_ref()) {
            // A font face combines a node's keys with its style's, so it may still change.
            // Anything else is named by this operation and provided by none: it is missing
            // whatever becomes of the skipped ones.
            let face = key.starts_with("face:") || key.starts_with("family:");
            if !face || self.reference(key) {
                return self.reference(key);
            }
        }
        let anything = !(self.nodes.is_empty() && self.prefixes.is_empty());
        if field == "nodes" && anything {
            return true;
        }
        // Sibling counts change with every skipped placement.
        let index = |parent: Option<&str>| {
            field == "index" && self.inside.contains(parent.unwrap_or(PROJECT))
        };
        match op {
            Operation::CreateNode {
                id,
                parent_id,
                props,
                ..
            } => {
                let parent = parent_id.as_deref();
                self.id(id)
                    || self.notes.contains(id)
                    || index(parent)
                    || parent.is_some_and(|p| self.context(store, p))
                    || self.references(store, props)
            }
            Operation::UpdateNode { id, props, .. } => {
                self.context(store, id) || self.references(store, props)
            }
            Operation::ReparentNode { id, parent_id, .. } => {
                index(Some(parent_id))
                    || self.inside.contains(id)
                    || self.context(store, id)
                    || self.context(store, parent_id)
            }
            Operation::ReorderNode { id, .. } => {
                let parent = chain(store, id)
                    .nth(1)
                    .map(|key| store.node(key).id.as_str());
                self.node(store, id) || index(parent)
            }
            Operation::DeleteSubtree { id } => {
                let users = context.and_then(|c| c.instance_ids.as_ref());
                let listed = users.map_or(0, Vec::len);
                self.node(store, id)
                    || self.inside.contains(id)
                    || users.is_some_and(|users| users.iter().any(|id| self.node(store, id)))
                    || (anything && context.and_then(|c| c.count).unwrap_or(0) > listed)
            }
            Operation::DuplicateSubtree {
                id,
                prefix,
                parent_id,
                ..
            } => {
                // Copies are checked like created nodes, whatever they hold.
                anything
                    || !self.references.is_empty()
                    || self.id(prefix)
                    || self.node(store, id)
                    || parent_id.as_ref().is_some_and(|p| self.node(store, p))
            }
            Operation::UpsertToken { token } => {
                let set = matches!(field, "tokens" | "token.themes" | "token.aliasId");
                (self.tokens && set) || self.references(store, &token.value)
            }
            Operation::UpsertStyle { style } => self.references(store, &style.value),
            Operation::CreateNote { id, node_id, .. } => {
                self.notes.contains(id) || self.id(id) || self.anchor(store, node_id)
            }
            Operation::UpdateNote { id, node_id, .. } => {
                self.note(store, id) || node_id.as_ref().is_some_and(|n| self.anchor(store, n))
            }
            Operation::ReplyNote { id, .. } | Operation::DeleteNote { id } => self.note(store, id),
        }
    }

    /// A note's node; a virtual one also depends on the instance's master.
    fn anchor(&self, store: &Store, node: &str) -> bool {
        match node.contains('/') {
            true => self.context(store, node.split('/').next().unwrap_or(node)),
            false => self.node(store, node),
        }
    }

    fn note(&self, store: &Store, id: &str) -> bool {
        let anchor = store.res.notes.get(id).map(|note| note.node_id.as_str());
        self.notes.contains(id) || anchor.is_some_and(|node| self.node(store, node))
    }

    /// What `error` reports missing is known to a caller now: later failures over it are
    /// consequences.
    pub(super) fn missing(&mut self, error: &StorageError) {
        let Some(key) = error.node.as_ref().and_then(|n| n.missing.clone()) else {
            return;
        };
        if let Some(("node" | "component", id)) = key.split_once(':') {
            self.nodes.insert(id.to_owned());
        }
        self.references.insert(key);
    }

    /// Marks what the skipped `op` would have written on `store`.
    pub(super) fn skip(&mut self, store: &Store, op: &Operation, error: &StorageError) {
        self.missing(error);
        match op {
            Operation::CreateNode { id, parent_id, .. } => {
                self.nodes.insert(id.clone());
                self.placed(store, parent_id.as_deref());
            }
            Operation::UpdateNode { id, .. } | Operation::ReorderNode { id, .. } => {
                self.changed(store, id);
            }
            Operation::ReparentNode { id, parent_id, .. } => {
                self.changed(store, id);
                self.placed(store, Some(parent_id));
            }
            Operation::DeleteSubtree { id } => {
                self.changed(store, id);
                if let Some(key) = store.key(id) {
                    let gone = store.subtree_keys(key).into_iter();
                    self.nodes.extend(gone.map(|k| store.node(k).id.clone()));
                }
            }
            Operation::DuplicateSubtree {
                id,
                prefix,
                parent_id,
                ..
            } => {
                self.prefixes.push(prefix.clone());
                let source = chain(store, id)
                    .nth(1)
                    .map(|key| store.node(key).id.clone());
                self.placed(store, parent_id.as_deref().or(source.as_deref()));
            }
            Operation::UpsertToken { token } => {
                self.tokens = true;
                self.references.insert(format!("token:{}", token.id));
            }
            Operation::UpsertStyle { style } => {
                self.references.insert(format!("style:{}", style.id));
            }
            Operation::CreateNote { id, .. }
            | Operation::ReplyNote { id, .. }
            | Operation::UpdateNote { id, .. }
            | Operation::DeleteNote { id } => {
                self.notes.insert(id.clone());
            }
        }
    }

    fn changed(&mut self, store: &Store, id: &str) {
        self.nodes.insert(id.to_owned());
        let parent = chain(store, id)
            .nth(1)
            .map(|key| store.node(key).id.clone());
        self.placed(store, parent.as_deref());
    }

    /// A child of `parent` is uncertain, so what `parent` and its ancestors hold is too.
    fn placed(&mut self, store: &Store, parent: Option<&str>) {
        let Some(parent) = parent else {
            self.inside.insert(PROJECT.to_owned());
            return;
        };
        self.inside.insert(parent.to_owned());
        let above = chain(store, parent).map(|key| store.node(key).id.clone());
        self.inside.extend(above);
    }
}

/// `id` (when it exists) and its ancestors, nearest first.
fn chain<'a>(store: &'a Store, id: &str) -> impl Iterator<Item = Key> + 'a {
    let start = store.key(id);
    let above = start.into_iter().flat_map(|key| store.ancestors(key));
    start.into_iter().chain(above)
}
