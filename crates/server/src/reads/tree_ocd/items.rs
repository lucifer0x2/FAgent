//! Which entries a read has, in an order the compiler accepts: alias targets before aliases,
//! masters before the masters and frames that use them.
use super::Source;
use crate::reads::index::TreeIndex;
use fagent_storage::{Node, NodeKind, Style, Token};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub(super) enum Item<'a> {
    Token(&'a Token),
    Style(&'a Style),
    Node(Placed<'a>),
    Field(String, Value),
}

pub(super) struct Placed<'a> {
    pub node: &'a Node,
    /// A node of a needed master: always complete, whatever `depth` and `properties` ask.
    pub definition: bool,
    /// Children left out by `depth`.
    pub omitted: usize,
    /// The page to print above it: set on the first node of the read directly under that page.
    pub page: Option<&'a Node>,
}

type Tree<'a> = Vec<(&'a Node, usize)>;

pub(super) fn items<'a>(source: &Source<'a>, fields: Vec<(String, Value)>) -> Vec<Item<'a>> {
    let s = source.snapshot;
    let keeps = |field: &str, id: &str| source.referenced.keeps_id(field, id);
    let tokens = s.tokens.iter().filter(|t| keeps("tokens", &t.id));
    let styles = s.styles.iter().filter(|x| keeps("styles", &x.id));
    let mut items: Vec<_> = aliases_last(tokens).into_iter().map(Item::Token).collect();
    items.extend(styles.map(Item::Style));

    let depth = source.req.depth;
    let within = source.ordered.iter().copied();
    let within: Tree = within
        .filter(|(_, d)| depth.is_none_or(|max| *d <= max))
        .collect();
    let mut pages = HashSet::new();
    let mut place = |node: &'a Node, definition: bool, omitted: usize| {
        let parent = node.parent_id.as_deref();
        let page = parent
            .and_then(|id| source.authored.get(id))
            .filter(|n| n.kind == NodeKind::Page && pages.insert(n.id.as_str()));
        Item::Node(Placed {
            node,
            definition,
            omitted,
            page,
        })
    };
    if source.req.instances.as_deref() != Some("expand") {
        for (node, _) in definitions(source.authored, &within).into_iter().flatten() {
            items.push(place(node, true, 0));
        }
    }
    for (node, d) in within {
        let omitted = match depth == Some(d) {
            true => source.index.child_count(&node.id),
            false => 0,
        };
        items.push(place(node, false, omitted));
    }
    items.extend(
        fields
            .into_iter()
            .map(|(field, item)| Item::Field(field, item)),
    );
    items
}

/// Tokens in ID order, except that the targets of an alias come before it.
fn aliases_last<'a>(tokens: impl Iterator<Item = &'a Token>) -> Vec<&'a Token> {
    let tokens: BTreeMap<_, _> = tokens.map(|t| (t.id.as_str(), t)).collect();
    let targets = |token: &'a Token| {
        let ids = fagent_storage::validate::alias_targets(token).into_iter();
        ids.filter_map(|id| tokens.get(id).copied()).collect()
    };
    dependencies_first(tokens.values().copied(), |t| t.id.as_str(), targets)
}

/// The tree of each master the listed nodes need, directly or through another master, once. A
/// master whose whole tree is printed anyway, in the scope or inside another one, is left out.
fn definitions<'a>(index: &TreeIndex<'a>, within: &[(&'a Node, usize)]) -> Vec<Tree<'a>> {
    let mut trees: BTreeMap<&str, Tree> = BTreeMap::new();
    let mut pending = used(within);
    while let Some(id) = pending.pop() {
        if !trees.contains_key(id) {
            let tree = index.preorder(Some(id));
            pending.extend(used(&tree));
            trees.insert(id, tree);
        }
    }
    let ids = |tree: &[(&'a Node, usize)]| tree.iter().map(|(n, _)| n.id.as_str()).collect();
    let printed: HashSet<&str> = ids(within);
    let nested: HashSet<&str> = trees
        .iter()
        .flat_map(|(root, tree)| ids(tree).into_iter().filter(move |id: &&str| id != root))
        .collect();
    trees.retain(|root, tree| {
        !nested.contains(root) && !tree.iter().all(|(n, _)| printed.contains(n.id.as_str()))
    });
    // The tree that defines each master, which may be nested in it.
    let owner: BTreeMap<&str, &Tree> = trees
        .values()
        .flat_map(|tree| tree.iter().map(move |(n, _)| (n.id.as_str(), tree)))
        .collect();
    let needs = |tree: &'_ Tree<'a>| -> Vec<&Tree<'a>> {
        used(tree)
            .iter()
            .filter_map(|id| owner.get(id).copied())
            .collect()
    };
    let ordered = dependencies_first(trees.values(), |tree| tree[0].0.id.as_str(), needs);
    ordered.into_iter().cloned().collect()
}

/// The masters the instances of `nodes` name.
fn used<'a>(nodes: &[(&'a Node, usize)]) -> Vec<&'a str> {
    let ids = nodes
        .iter()
        .filter_map(|(n, _)| n.typed_props().component_id());
    ids.collect::<BTreeSet<_>>().into_iter().collect()
}

/// `all` in order, each after what it `needs`. Storage rejects cycles; one in a stored project
/// only loses the order, not an item.
fn dependencies_first<'a, T: ?Sized>(
    all: impl Iterator<Item = &'a T>,
    id: impl Fn(&'a T) -> &'a str,
    needs: impl Fn(&'a T) -> Vec<&'a T>,
) -> Vec<&'a T> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for start in all {
        let mut stack = vec![(start, false)];
        while let Some((item, ready)) = stack.pop() {
            if ready {
                out.push(item);
            } else if seen.insert(id(item)) {
                stack.push((item, true));
                stack.extend(needs(item).into_iter().rev().map(|need| (need, false)));
            }
        }
    }
    out
}
