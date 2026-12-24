//! Instance expansion over a validation [`Lookup`], node for node the expansion
//! `Candidate::validate` makes: it expands a map keyed by id, so children come in id
//! order (not sibling order).
use crate::instances::{expand_with, Children, Lookup as Expansion, Prune};
use crate::validate::Lookup;
use crate::{Node, Result};

struct Authored<'a>(&'a dyn Lookup);

impl Expansion for Authored<'_> {
    fn node(&self, id: &str) -> Option<&Node> {
        self.0.node(id)
    }

    fn children(&self, id: &str) -> Children<'_> {
        let mut children = self.0.children(id);
        children.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        Children::Indexed(Box::new(children.into_iter()))
    }
}

/// The expansion of `instances` (authored instances, in the order given): each root
/// followed by its virtual descendants, as `instances::expand` places them. Fails past
/// `max_nodes`, the batch's expanded-node limit.
pub(super) fn expand(
    lookup: &dyn Lookup,
    instances: &[&Node],
    max_nodes: usize,
) -> Result<Vec<Node>> {
    expand_with(&Authored(lookup), instances, max_nodes)
}

/// The expansion of one authored `instance` restricted to `prune` (the slot pass), in the
/// same order as [`expand`]. Fails past `max_nodes`.
pub(super) fn expand_pruned(
    lookup: &dyn Lookup,
    instance: &Node,
    max_nodes: usize,
    prune: &Prune,
) -> Result<Vec<Node>> {
    crate::instances::expand_pruned(&Authored(lookup), instance, max_nodes, prune)
}
