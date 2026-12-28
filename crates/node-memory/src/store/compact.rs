//! Leaving the ids of deleted nodes behind. Ids are never reused, so creating and deleting
//! nodes with fresh ids grows the interner, the trie leaves and the reference keys.
use super::{Derived, Key, Store};
use std::sync::Arc;

/// Interned ids beyond twice the live nodes a project may carry before it counts as sparse.
const SLACK: usize = 4096;

impl Store {
    /// Whether the interned node ids greatly outnumber the live nodes.
    pub(crate) fn sparse(&self) -> bool {
        self.ids.len() > 2 * self.len() + SLACK
    }

    /// The same content under new keys, without the names of deleted nodes. Nodes and
    /// resources stay shared with `self`; only the indexes are built again.
    pub(crate) fn compacted(&self) -> Self {
        let mut next = Self {
            props: self.props.clone(),
            res: self.res.clone(),
            ..Self::default()
        };
        next.reserve(self.len());
        let mut moved: Vec<Option<Key>> = vec![None; self.ids.len()];
        for (key, slot) in self.iter() {
            moved[key.0 as usize] = Some(next.allocate(slot.clone()));
        }
        let to = |key: Key| moved[key.0 as usize].expect("live node key");
        let list = |keys: &[Key]| Arc::new(keys.iter().copied().map(to).collect());
        for &key in moved.iter().flatten() {
            let slot = next.slot_mut(key);
            slot.parent = slot.parent.map(to);
            if !slot.children.is_empty() {
                slot.children = list(&slot.children);
            }
            slot.derived = Derived {
                page: to(slot.derived.page),
                root: slot.derived.root.map(to),
                master: slot.derived.master.map(to),
            };
        }
        next.pages = list(&self.pages);
        next
    }
}
