//! Structural write errors, shared by `Candidate` and `fagent-node-memory` so both
//! report the same text. Each names the node (also as `nodeId`), the field and the
//! current value an agent needs to fix its batch without a re-read (Task28 I3).
use crate::{NodeKind, StorageError};

fn on(mut error: StorageError, id: &str) -> StorageError {
    error.node_context().node_id = Some(id.into());
    error
}

/// An error on node `id` whose cause is that node `missing` does not exist.
fn absent(mut error: StorageError, id: &str, missing: &str) -> StorageError {
    error.node_context().missing = Some(format!("node:{missing}"));
    on(error, id)
}

pub fn missing_node(id: &str) -> StorageError {
    let message = format!("Node `{id}` does not exist (deleted or never created)");
    absent(StorageError::validation("id", &message), id, id)
}

pub fn duplicate_node(id: &str) -> StorageError {
    let message = format!("Node ID `{id}` already exists; choose another ID or update it");
    on(StorageError::validation("id", &message), id)
}

pub fn missing_parent(id: &str, parent: &str) -> StorageError {
    let message = format!(
        "Parent `{parent}` of `{id}` does not exist (deleted or never created); forward references are not supported"
    );
    absent(StorageError::validation("parentId", &message), id, parent)
}

pub fn not_container(id: &str, parent: &str, parent_kind: &str) -> StorageError {
    let message = format!(
        "Parent `{parent}` of `{id}` is a {parent_kind}; parent must be a page, frame, group or instance"
    );
    on(StorageError::validation("parentId", &message), id)
}

/// A page shows its frames only, so a vector right under one would never be seen or exported. For
/// an instance `kind` is that of its master.
pub fn placed(id: &str, kind: &NodeKind, parent: &NodeKind) -> crate::Result<()> {
    if (kind, parent) != (&NodeKind::Vector, &NodeKind::Page) {
        return Ok(());
    }
    let message = "A page shows only frames; put the vector in a frame, for example frame#icons";
    Err(on(StorageError::validation("parentId", message), id))
}

pub fn cycle(id: &str, parent: &str) -> StorageError {
    let message = format!("Tree cycle detected: `{parent}` is `{id}` or one of its descendants");
    on(StorageError::validation("parentId", &message), id)
}

/// `siblings` counts the other children of `parent` (`None`: the project's pages).
pub fn index_out_of_bounds(
    id: &str,
    index: usize,
    parent: Option<&str>,
    siblings: usize,
) -> StorageError {
    let under = match parent {
        Some(parent) => format!("parent `{parent}`"),
        None => "the project's pages".into(),
    };
    let message = format!(
        "Sibling index {index} is out of bounds: {under} has {siblings} other children (use 0–{siblings})"
    );
    on(StorageError::validation("index", &message), id)
}
