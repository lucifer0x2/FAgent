//! The other failures of a rejected batch. A caller that learns of one failure per attempt
//! pays a whole attempt for each, so a rejection also carries the failures of operations
//! that nothing already reported can have caused.
//!
//! The batch runs once more on a clone of the base, skipping each operation that fails.
//! What a skipped operation would have written is *uncertain* from then on
//! ([`Uncertain`]): a later failure that reads any of it is dropped, since fixing the first
//! failure may fix it too, and makes its own writes uncertain in turn. A failure is
//! therefore reported only when the same operation fails the same way however the reported
//! ones are fixed. A reference to something that exists nowhere is such a failure even in
//! an operation that is otherwise dropped.
use super::uncertain::Uncertain;
use super::Txn;
use crate::store::Store;
use fagent_scene_input::validate::{missing_reference, reference_keys};
use fagent_scene_input::{Operation, StorageError, MAX_FAILURES};
use serde_json::Value;

struct Others<'a> {
    ops: &'a [Operation],
    found: Vec<StorageError>,
    uncertain: Uncertain,
}

/// Up to [`MAX_FAILURES`] failures of `ops` on `base` besides `first`, the one the batch was
/// rejected with, in operation order. One more than a report holds, so its writer can tell
/// that there are more.
pub(crate) fn others(
    base: &Store,
    ops: &[Operation],
    first: &StorageError,
    max_nodes: usize,
) -> Vec<StorageError> {
    let mut store = base.clone();
    let mut others = Others {
        ops,
        found: Vec::new(),
        uncertain: Uncertain::default(),
    };
    if first.op_index.is_none() {
        others.uncertain.missing(first);
    }
    let mut applied = Vec::new();
    for (index, op) in ops.iter().enumerate() {
        if others.found.len() >= MAX_FAILURES {
            return others.found;
        }
        let saved = store.clone();
        let error = match Txn::new(&mut store, max_nodes, 0).apply(op) {
            Ok(()) => {
                applied.push(index);
                continue;
            }
            Err(rejection) => rejection.into_error(),
        };
        store = saved;
        let caused = others.uncertain.caused(&store, op, &error);
        others.uncertain.skip(&store, op, &error);
        if first.op_index != Some(index) && !caused {
            others.found.push(error.at(index));
        }
        others.references(&store, index, written(op));
    }
    // References an instance's overrides make are checked at the end of a batch, on the
    // props the node ends with.
    for index in applied {
        if let Operation::CreateNode { id, .. } | Operation::UpdateNode { id, .. } = &ops[index] {
            let node = store.get(id).map(|slot| slot.node.clone());
            if let Some(node) = node.filter(|_| !others.uncertain.node(&store, id)) {
                others.references(&store, index, Some(&node.props));
            }
        }
    }
    others.found.sort_by_key(|e| e.op_index);
    others.found.truncate(MAX_FAILURES);
    others.found
}

impl Others<'_> {
    /// Reports what `value`, written by operation `index`, refers to and `store` lacks,
    /// once per missing thing.
    fn references(&mut self, store: &Store, index: usize, value: Option<&Value>) {
        for key in value.map(reference_keys).unwrap_or_default() {
            if self.uncertain.reference(&key) {
                continue;
            }
            let Some(mut error) = missing_reference(store, &key) else {
                continue;
            };
            self.uncertain.missing(&error);
            if let Operation::CreateNode { id, .. } | Operation::UpdateNode { id, .. } =
                &self.ops[index]
            {
                error.node_context().node_id = Some(id.clone());
            }
            self.found.push(error.at(index));
        }
    }
}

/// The JSON an operation writes, whose references must exist.
fn written(op: &Operation) -> Option<&Value> {
    match op {
        Operation::CreateNode { props, .. } | Operation::UpdateNode { props, .. } => Some(props),
        Operation::UpsertToken { token } => Some(&token.value),
        Operation::UpsertStyle { style } => Some(&style.value),
        _ => None,
    }
}
