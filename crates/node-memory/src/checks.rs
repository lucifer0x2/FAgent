//! Structural validation shared by load and writes. Error codes, fields and messages
//! follow `Candidate::apply` in `fagent-scene-input`; property validation is not
//! run here.
use crate::store::{Key, Store};
use fagent_scene_input::validate::{structural, valid_id};
use fagent_scene_input::{Node, NodeKind, Result, StorageError};

/// Maximum chain length (node plus ancestors), as `Candidate` checks it.
pub(crate) const MAX_DEPTH: usize = 128;

fn readonly(instance: &str) -> StorageError {
    StorageError::new(
        "INSTANCE_CHILD_READONLY",
        &format!("Virtual children are read-only; update_node {instance} props.overrides, or fill a slot: create_node parentId {instance} with props.slotId"),
    )
}

/// Ids with `/` name virtual instance children, which are never authored. Checks the
/// operation's node id, then its parent id (`instance_write_guard`).
pub(crate) fn not_virtual(id: &str, parent: Option<&str>) -> Result<()> {
    match id.split_once('/').or_else(|| parent?.split_once('/')) {
        Some((instance, _)) => Err(readonly(instance)),
        None => Ok(()),
    }
}

/// A valid authored id (`values::id`).
pub(crate) fn valid(id: &str) -> Result<()> {
    match valid_id(id) {
        true => Ok(()),
        false => Err(StorageError::validation(
            "id",
            "ID must contain 1–128 ASCII letters, digits, underscores or hyphens",
        )),
    }
}

pub(crate) fn too_many(max_nodes: usize) -> StorageError {
    StorageError::validation(
        "nodes",
        &format!("Project exceeds {max_nodes} authored nodes"),
    )
}

pub(crate) fn missing(id: &str) -> StorageError {
    structural::missing_node(id)
}

/// An existing node.
pub(crate) fn existing(store: &Store, id: &str) -> Result<Key> {
    store.key(id).ok_or_else(|| missing(id))
}

fn pages_are_roots() -> StorageError {
    StorageError::validation("parentId", "Pages must be roots")
}

pub(crate) fn cycle(id: &str, parent: &str) -> StorageError {
    structural::cycle(id, parent)
}

/// A cycle found while loading stored rows, not caused by one operation.
pub(crate) fn stored_cycle() -> StorageError {
    StorageError::validation("parentId", "Tree cycle detected")
}

/// The parent a node `id` of `kind` may have: none for pages, an existing container
/// otherwise. A node naming itself as parent fails as `Candidate` sees it: a cycle when
/// it is a container, a non-container parent otherwise.
pub(crate) fn parent(
    store: &Store,
    id: &str,
    kind: &NodeKind,
    parent: Option<&str>,
) -> Result<Option<Key>> {
    match (kind, parent) {
        (NodeKind::Page, None) => Ok(None),
        (NodeKind::Page, Some(_)) => Err(pages_are_roots()),
        (_, None) => Err(StorageError::validation(
            "parentId",
            "Non-page nodes require a parent",
        )),
        (_, Some(p)) if p == id => match kind.accepts_children() {
            true => Err(cycle(id, p)),
            false => Err(structural::not_container(id, p, kind.as_str())),
        },
        (_, Some(p)) => {
            let key = store
                .key(p)
                .ok_or_else(|| structural::missing_parent(id, p))?;
            let parent_kind = &store.node(key).kind;
            match parent_kind.accepts_children() {
                true => structural::placed(id, kind, parent_kind).map(|()| Some(key)),
                false => Err(structural::not_container(id, p, parent_kind.as_str())),
            }
        }
    }
}

/// Whether a node `id` of `kind` can be created under `parent_id`; returns its parent.
pub(crate) fn new_node(
    store: &Store,
    id: &str,
    kind: &NodeKind,
    parent_id: Option<&str>,
) -> Result<Option<Key>> {
    not_virtual(id, parent_id)?;
    valid(id)?;
    if store.contains(id) {
        return Err(structural::duplicate_node(id));
    }
    if store.res.notes.contains_key(id) {
        return Err(StorageError::validation(
            "id",
            "ID already belongs to a note",
        ));
    }
    let parent = parent(store, id, kind, parent_id)?;
    depth(1 + parent.map_or(0, |p| depth_of(store, p)))?;
    Ok(parent)
}

/// Fails when a node at `depth` (1 for a page) exceeds the maximum depth.
pub(crate) fn depth(depth: usize) -> Result<()> {
    match depth > MAX_DEPTH {
        true => Err(StorageError::validation(
            "parentId",
            "Tree exceeds maximum depth 128",
        )),
        false => Ok(()),
    }
}

/// Chain length of `key` (itself plus ancestors), counting at most `MAX_DEPTH + 1`.
pub(crate) fn depth_of(store: &Store, key: Key) -> usize {
    1 + store.ancestors(key).take(MAX_DEPTH).count()
}

/// A master would lose its component status or be deleted while instances use it.
/// Instance ids are sorted; at most 20 are listed, with the full count.
pub(crate) fn component_in_use(mut users: Vec<String>) -> StorageError {
    users.sort();
    let mut error = StorageError::new(
        "COMPONENT_IN_USE",
        "Delete dependent instances before deleting their component",
    );
    error.node_context().instance_ids = Some(users.iter().take(20).cloned().collect());
    error.node_context().count = Some(users.len());
    error
}

/// Load-time check of a stored node's parent (same rules as writes).
pub(crate) fn stored_parent(store: &Store, node: &Node) -> Result<Option<Key>> {
    parent(store, &node.id, &node.kind, node.parent_id.as_deref())
}
