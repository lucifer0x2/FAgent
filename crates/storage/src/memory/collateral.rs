//! What a staged batch changes beside what its operations name (`BatchResult::collateral`),
//! from the rows the engine wrote and deleted: they are known by kind, unlike `changed_ids`,
//! and only here, before the next commit.
use crate::{Collateral, Operation, LISTED_CHANGES};
use fagent_node_memory::Prepared;
use std::collections::HashSet;

/// `None` when `changed_ids` is short enough to read whole.
pub(crate) fn of(prepared: &Prepared<'_>, operations: &[Operation]) -> Option<Collateral> {
    if prepared.changed_ids().len() <= LISTED_CHANGES {
        return None;
    }
    let copies = prepared.id_map().values().flat_map(|map| map.values());
    let named: HashSet<&str> = operations
        .iter()
        .filter_map(target)
        .chain(copies.map(String::as_str))
        .collect();
    let (written, deleted) = prepared.changed_nodes();
    let beside = |id: &&String| !named.contains(id.as_str());
    let collateral = written.iter().chain(deleted).filter(beside);
    Some(Collateral {
        count: collateral.clone().count(),
        ids: collateral.take(LISTED_CHANGES).cloned().collect(),
    })
}

/// The node an operation writes. A `parentId` or a source copied from is read, not written:
/// when such a node changes too, that is worth telling.
fn target(op: &Operation) -> Option<&str> {
    match op {
        Operation::CreateNode { id, .. }
        | Operation::UpdateNode { id, .. }
        | Operation::ReparentNode { id, .. }
        | Operation::ReorderNode { id, .. }
        | Operation::DeleteSubtree { id } => Some(id),
        _ => None,
    }
}
