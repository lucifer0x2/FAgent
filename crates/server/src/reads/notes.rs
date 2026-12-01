//! Notes in a `get_design_context` read: those anchored to the frame's ancestors (outermost
//! first), then to the frame and its descendants in preorder; one node's notes by ID. A note
//! on a virtual node (`virtualPath`) is listed with its instance and gets
//! `virtualPathMissing:true` when its instance no longer expands to that path.
use super::index::TreeIndex;
use fagent_storage::{Node, Note, Snapshot};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub(super) enum Filter {
    /// Unresolved notes only (the default).
    Open,
    /// Resolved notes too; they carry `resolved:true`.
    All,
    None,
}

/// `("notes", note)` page entries for the frame `scope` whose subtree is `ordered`.
pub(super) fn entries(
    s: &Snapshot,
    index: &TreeIndex,
    expanded: &TreeIndex,
    scope: &str,
    ordered: &[(&Node, usize)],
    filter: Option<Filter>,
) -> Vec<(String, Value)> {
    entries_indexed(s.notes.iter(), index, expanded, scope, ordered, filter)
}

pub(super) fn entries_indexed<'a>(
    notes: impl IntoIterator<Item = &'a Note>,
    index: &TreeIndex,
    expanded: &TreeIndex,
    scope: &str,
    ordered: &[(&Node, usize)],
    filter: Option<Filter>,
) -> Vec<(String, Value)> {
    let filter = filter.unwrap_or(Filter::Open);
    if filter == Filter::None {
        return Vec::new();
    }
    // Snapshot notes are ordered by ID, so each node's list stays in ID order.
    let mut by_node: HashMap<&str, Vec<&Note>> = HashMap::new();
    for note in notes
        .into_iter()
        .filter(|n| filter == Filter::All || !n.resolved)
    {
        by_node.entry(note.node_id.as_str()).or_default().push(note);
    }
    let ancestors = index.ancestors(scope, None);
    let nodes = ancestors
        .iter()
        .copied()
        .chain(ordered.iter().map(|(n, _)| *n));
    nodes
        .filter_map(|node| by_node.remove(node.id.as_str()))
        .flatten()
        .map(|note| ("notes".to_string(), entry(note, expanded)))
        .collect()
}

/// The note as stored; a virtual path its expanded instance lacks is flagged (an instance
/// outside the expanded scope is not judged).
fn entry(note: &Note, expanded: &TreeIndex) -> Value {
    let mut value = json!(note);
    if let Some(path) = &note.virtual_path {
        let missing = expanded.get(&note.node_id).is_some()
            && expanded.get(&format!("{}/{path}", note.node_id)).is_none();
        if missing {
            value["virtualPathMissing"] = json!(true);
        }
    }
    value
}
