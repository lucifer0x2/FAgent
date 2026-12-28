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
//!
//! References in an instance's `overrides` are looked up when the batch ends, so they may
//! name what a later operation creates, and only the ones the instance still holds count.
//! They are judged after the last operation, against the operation that wrote each.
use super::uncertain::Uncertain;
use super::{references, Txn};
use crate::checks;
use crate::store::Store;
use fagent_scene_input::validate::{is_missing, missing_reference};
use fagent_scene_input::{Operation, Result, StorageError, MAX_FAILURES};
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

struct Others<'a> {
    ops: &'a [Operation],
    found: Vec<StorageError>,
    uncertain: Uncertain,
    overrides: Vec<Overrides<'a>>,
}

/// The references operation `index` writes in the overrides of instance `node`.
struct Overrides<'a> {
    index: usize,
    node: &'a str,
    /// `None` when the operation was applied.
    failed: Option<Place>,
    written: Vec<references::Placed>,
}

/// Where the node of a failed operation is: itself and the IDs above it, none when its parent
/// does not exist or that is uncertain.
type Place = HashSet<String>;

/// Up to [`MAX_FAILURES`] failures of `ops` on `base` besides `first`, the one the batch was
/// rejected with, in operation order. One more than a report holds, so its writer can tell
/// that there are more. Finding one may read the whole project, so the search ends with the
/// last one that is reported.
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
        overrides: Vec::new(),
    };
    if first.op_index.is_none() {
        others.uncertain.missing(first);
    }
    // What a failure goes back to, and the operations applied since. A clone for each
    // operation would copy the maps of tokens, styles and notes at each write to them.
    let mut saved = store.clone();
    let mut since: Vec<&Operation> = Vec::new();
    for (index, op) in ops.iter().enumerate() {
        if others.full() {
            break;
        }
        let direct = references::direct(&store, op);
        let error = if others.uncertain.hopeless(&store, op, &direct) {
            placed(&store, op).err()
        } else {
            let carried = others.uncertain.carried(&store, op);
            match Txn::new(&mut store, max_nodes, 0).apply(op) {
                Ok(()) => {
                    others.uncertain.applied(carried);
                    since.push(op);
                    others.overrides(&store, index, None);
                    continue;
                }
                Err(rejection) => {
                    store = saved;
                    for op in since.drain(..) {
                        let again = Txn::new(&mut store, max_nodes, 0).apply(op);
                        debug_assert!(again.is_ok(), "applied before");
                    }
                    saved = store.clone();
                    Some(rejection.into_error())
                }
            }
        };
        let caused = |error: &StorageError| others.uncertain.caused(&store, op, error);
        let own = error.as_ref().is_some_and(|error| !caused(error));
        // An uncertain one may be anywhere.
        let known = above(op).is_none_or(|id| !others.uncertain.node(&store, id));
        let place = match known {
            true => place(&store, op),
            false => Place::new(),
        };
        others.uncertain.skip(&store, op);
        if let Some(error) = error {
            others.uncertain.missing(&error);
            if own && first.op_index != Some(index) {
                others.found.push(error.at(index));
            }
        }
        for key in direct {
            others.reference(&store, index, &key);
        }
        others.overrides(&store, index, Some(place));
    }
    others.missing_overrides(&store);
    others.found.sort_by_key(|e| e.op_index);
    others.found
}

/// The checks of `op` that need nothing but the nodes it names: they hold for an operation
/// that was not tried.
fn placed(store: &Store, op: &Operation) -> Result<()> {
    match op {
        Operation::CreateNode {
            id,
            kind,
            parent_id,
            ..
        } => checks::new_node(store, id, kind, parent_id.as_deref()).map(drop),
        Operation::UpdateNode { id, .. } => {
            checks::not_virtual(id, None)?;
            checks::existing(store, id).map(drop)
        }
        _ => Ok(()),
    }
}

/// The node that `op` writes in or on.
fn above(op: &Operation) -> Option<&str> {
    match op {
        Operation::CreateNode { parent_id, .. } => parent_id.as_deref(),
        Operation::UpdateNode { id, .. } => Some(id),
        _ => None,
    }
}

fn place(store: &Store, op: &Operation) -> Place {
    let (Operation::CreateNode { id, .. } | Operation::UpdateNode { id, .. }) = op else {
        return Place::new();
    };
    let above = above(op).and_then(|above| store.key(above));
    let chain = above.into_iter().flat_map(|key| {
        let keys = std::iter::once(key).chain(store.ancestors(key));
        keys.map(|key| store.node(key).id.clone())
    });
    let mut place: Place = chain.collect();
    if !place.is_empty() {
        place.insert(id.clone());
    }
    place
}

/// Whether `a` and `b` have no key in common.
fn apart(a: &Map<String, Value>, b: &Map<String, Value>) -> bool {
    let (few, many) = if a.len() < b.len() { (a, b) } else { (b, a) };
    few.keys().all(|key| !many.contains_key(key))
}

impl<'a> Others<'a> {
    fn full(&self) -> bool {
        self.found.len() >= MAX_FAILURES
    }

    /// Reports `key`, written by operation `index`, when `store` lacks it: once, whoever else
    /// refers to it.
    fn reference(&mut self, store: &Store, index: usize, key: &str) {
        if self.full() || self.uncertain.reference(key) || !is_missing(store, key) {
            return;
        }
        // Neither the token that is written nor a component around the node can be meant.
        let op = &self.ops[index];
        let without: Vec<String> = match op {
            Operation::UpsertToken { token } => vec![token.id.clone()],
            _ => place(store, op).into_iter().collect(),
        };
        let without: Vec<&str> = without.iter().map(String::as_str).collect();
        let Some(mut error) = missing_reference(store, key, &without) else {
            return;
        };
        self.uncertain.missing(&error);
        if let Operation::CreateNode { id, .. } | Operation::UpdateNode { id, .. } = op {
            error.node_context().node_id = Some(id.clone());
        }
        self.found.push(error.at(index));
    }

    /// Keeps the references operation `index` writes in overrides.
    fn overrides(&mut self, store: &Store, index: usize, failed: Option<Place>) {
        let ops = self.ops;
        let Some((node, value)) = references::overrides(store, &ops[index]) else {
            return;
        };
        self.overrides.push(Overrides {
            index,
            node,
            failed,
            written: references::overridden(value),
        });
    }

    /// Reports the references in overrides that `store`, the state after the last operation,
    /// lacks. The last operation that wrote one where it stands is the one to correct.
    fn missing_overrides(&mut self, store: &Store) {
        let mut held: HashMap<&str, HashSet<references::Placed>> = HashMap::new();
        let mut writers: HashMap<(&str, &references::Placed), usize> = HashMap::new();
        let mut missing: BTreeSet<(usize, &str)> = BTreeSet::new();
        let all = std::mem::take(&mut self.overrides);
        for overrides in &all {
            let lacking = (overrides.written.iter()).filter(|(_, key)| is_missing(store, key));
            let node = overrides.node;
            if let Some(place) = &overrides.failed {
                // Corrected, the operation would write them.
                if self.stays(overrides.index, node, place) {
                    missing.extend(lacking.map(|(_, key)| (overrides.index, key.as_str())));
                }
                continue;
            }
            let held = held.entry(node).or_insert_with(|| {
                let slot = store
                    .get(node)
                    .filter(|_| !self.uncertain.node(store, node));
                let held = slot.and_then(|slot| slot.node.props.get("overrides"));
                held.map(references::overridden)
                    .into_iter()
                    .flatten()
                    .collect()
            });
            for placed in lacking.filter(|placed| held.contains(*placed)) {
                writers.insert((node, placed), overrides.index);
            }
        }
        let written = writers
            .iter()
            .map(|((_, (_, key)), index)| (*index, key.as_str()));
        missing.extend(written);
        for (index, key) in missing {
            self.reference(store, index, key);
        }
    }

    /// Whether no operation after the failed operation `index` can take away the overrides it
    /// writes on `node`: by writing them again, or by deleting something the node is in.
    fn stays(&self, index: usize, node: &str, place: &Place) -> bool {
        let written = match &self.ops[index] {
            Operation::CreateNode { props, .. } | Operation::UpdateNode { props, .. } => {
                props.get("overrides").and_then(Value::as_object)
            }
            _ => None,
        };
        self.ops[index + 1..].iter().all(|op| match op {
            Operation::DeleteSubtree { id } => !place.is_empty() && !place.contains(id),
            Operation::ReparentNode { id, .. } => !place.contains(id),
            Operation::CreateNode { id, .. } => id != node,
            Operation::UpdateNode { id, props, merge } => {
                id != node
                    || match (props.get("overrides"), written) {
                        (None, _) => true,
                        // A merge keeps the overrides of the targets it does not name.
                        (Some(Value::Object(later)), Some(written)) if *merge => {
                            apart(written, later)
                        }
                        _ => false,
                    }
            }
            _ => true,
        })
    }
}
