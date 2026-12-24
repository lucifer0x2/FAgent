//! A read-only `Candidate` lookup with a prebuilt children index, for whole-project checks
//! that ask for the children of many nodes. The `Candidate` oracle scans every node per
//! `children` call, which made instance checks quadratic in the project size.
use super::lookup::{sibling_order, Lookup};
use super::Candidate;
use crate::model::*;
use std::collections::HashMap;

/// Valid while the candidate is not mutated; build it inside one read-only check.
pub(super) struct IndexedCandidate<'a> {
    /// The oracle, as a lookup: `Candidate` has inherent methods of the same names.
    oracle: &'a dyn Lookup,
    children: HashMap<&'a str, Vec<&'a Node>>,
}

impl<'a> IndexedCandidate<'a> {
    pub(super) fn new(candidate: &'a Candidate) -> Self {
        let mut children: HashMap<&str, Vec<&Node>> = HashMap::new();
        for node in candidate.nodes.values() {
            if let Some(parent) = node.parent_id.as_deref() {
                children.entry(parent).or_default().push(node);
            }
        }
        for list in children.values_mut() {
            sibling_order(list);
        }
        Self {
            oracle: candidate,
            children,
        }
    }
}

/// Every answer but `children` (and the `descendants` built on it) is the oracle's own.
impl Lookup for IndexedCandidate<'_> {
    fn node(&self, id: &str) -> Option<&Node> {
        self.oracle.node(id)
    }
    fn node_count(&self) -> usize {
        self.oracle.node_count()
    }
    fn pages(&self) -> Vec<&Node> {
        self.oracle.pages()
    }
    fn children(&self, id: &str) -> Vec<&Node> {
        self.children.get(id).cloned().unwrap_or_default()
    }
    fn referencing(&self, key: &str) -> Vec<&str> {
        self.oracle.referencing(key)
    }
    fn token(&self, id: &str) -> Option<&Token> {
        self.oracle.token(id)
    }
    fn tokens(&self) -> Box<dyn Iterator<Item = &Token> + '_> {
        self.oracle.tokens()
    }
    fn token_count(&self) -> usize {
        self.oracle.token_count()
    }
    fn style(&self, id: &str) -> Option<&Style> {
        self.oracle.style(id)
    }
    fn styles(&self) -> Box<dyn Iterator<Item = &Style> + '_> {
        self.oracle.styles()
    }
    fn font(&self, id: &str) -> Option<&Font> {
        self.oracle.font(id)
    }
    fn fonts(&self) -> Box<dyn Iterator<Item = &Font> + '_> {
        self.oracle.fonts()
    }
    fn asset(&self, id: &str) -> Option<&Asset> {
        self.oracle.asset(id)
    }
    fn note(&self, id: &str) -> Option<&Note> {
        self.oracle.note(id)
    }
    fn note_count(&self) -> usize {
        self.oracle.note_count()
    }
    fn notes_on(&self, node: &str) -> Vec<&Note> {
        self.oracle.notes_on(node)
    }
    fn component_users(&self, master: &str) -> Vec<&str> {
        self.oracle.component_users(master)
    }
    fn incoming_links(&self, target: &str) -> Vec<&str> {
        self.oracle.incoming_links(target)
    }
}
