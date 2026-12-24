//! What an MCP client is told a large batch changed. The full `changedIds` stays in the commit
//! event, the prerender choice, history and stored replays; a client reads most of it only to
//! find what it did not ask for. Above [`LISTED`] IDs its result therefore has `changedCount`
//! and `collateralIds`: the changed nodes that no operation targets or creates, such as what
//! a deleted node held, renumbered siblings and nodes whose links went with their target.
use crate::state::AppState;
use serde_json::{json, Value};
use std::collections::HashSet;

/// The most IDs a result lists, of each kind.
const LISTED: usize = 20;

/// The IDs the operations of a batch write by name.
pub struct Targets {
    all: HashSet<String>,
    /// The ones whose subtree the batch deletes.
    deleted: HashSet<String>,
}

impl Targets {
    /// A `parentId` or a source copied from is read, not written: when such a node changes
    /// too, that is worth telling.
    pub fn of(operations: &Value) -> Self {
        let mut targets = Self {
            all: HashSet::new(),
            deleted: HashSet::new(),
        };
        for op in operations.as_array().into_iter().flatten() {
            let id = [&op["id"], &op["token"]["id"], &op["style"]["id"]];
            let Some(id) = id.into_iter().find_map(Value::as_str) else {
                continue;
            };
            match op["op"].as_str() {
                Some("duplicate_subtree") => continue,
                Some("delete_subtree") => drop(targets.deleted.insert(id.to_owned())),
                _ => {}
            }
            targets.all.insert(id.to_owned());
        }
        targets
    }

    /// Replaces a long `changedIds` in a batch result, a preview's or a replay's.
    pub async fn summarize(self, state: &AppState, result: &mut Value) {
        let Some(changed) = result["changedIds"].as_array() else {
            return;
        };
        let count = changed.len();
        if count <= LISTED {
            return;
        }
        let mut collateral = self.collateral(changed, result);
        let others = collateral.len();
        if let (true, Some(project)) = (others > LISTED, result["projectId"].as_str()) {
            collateral = self.staying_first(state, project, collateral).await;
        }
        collateral.truncate(LISTED);
        let Some(result) = result.as_object_mut() else {
            return;
        };
        result.remove("changedIds");
        result.insert("changedCount".into(), json!(count));
        if others > 0 {
            result.insert("collateralIds".into(), json!(collateral));
        }
        if others > LISTED {
            result.insert("collateralCount".into(), json!(others));
        }
    }

    fn collateral(&self, changed: &[Value], result: &Value) -> Vec<String> {
        let copies = result["idMap"].as_object().into_iter().flatten();
        let copies = copies.filter_map(|(_, map)| map.as_object());
        let copies = copies.flat_map(|map| map.values());
        // Notes that went with their node have a list of their own.
        let notes = result["deletedNoteIds"].as_array().into_iter().flatten();
        let known: HashSet<&str> = copies.chain(notes).filter_map(Value::as_str).collect();
        let changed = changed.iter().filter_map(Value::as_str);
        let collateral = changed.filter(|id| !known.contains(id) && !self.all.contains(*id));
        collateral.map(str::to_owned).collect()
    }

    /// A list that will be cut starts with the nodes that stay: a caller expects a deleted
    /// node to take its content along, not a change elsewhere. A replay is judged by the
    /// project as it is now. Without a readable project the order stays.
    async fn staying_first(self, state: &AppState, project: &str, ids: Vec<String>) -> Vec<String> {
        let (project, unsorted) = (project.to_owned(), ids.clone());
        let sorted = state.db(move |store| {
            let shared = store.reader_snapshot(&project)?.shared;
            let Some(scoped) = shared.trusted_scoped()? else {
                return Ok(ids);
            };
            // Committed, a deleted node is not found; previewed, its ancestor is a target.
            let goes = |id: &String| {
                let mut next = Some(id.as_str());
                // No stored tree is deeper than 128.
                for _ in 0..=128 {
                    let Some(id) = next else { return false };
                    match scoped.node(id) {
                        Some(node) if !self.deleted.contains(id) => {
                            next = node.parent_id.as_deref()
                        }
                        _ => return true,
                    }
                }
                false
            };
            let (gone, mut staying): (Vec<_>, Vec<_>) = ids.into_iter().partition(goes);
            staying.extend(gone);
            Ok(staying)
        });
        sorted.await.unwrap_or(unsorted)
    }
}
