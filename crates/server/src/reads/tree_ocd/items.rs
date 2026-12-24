//! Which entries a read has, in an order the compiler accepts: alias targets before aliases,
//! masters before the masters and frames that use them.
use super::Source;
use crate::reads::index::TreeIndex;
use fagent_storage::{Node, NodeKind, Style, Token};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub(super) enum Item<'a> {
    Token(&'a Token),
    Style(&'a Style),
    Node(Placed<'a>),
    Field(String, Value),
}

pub(super) struct Placed<'a> {
    pub node: &'a Node,
    /// A node the read lists only because a master needs it: outside the scope or below `depth`.
    pub definition: bool,
    /// A node of a needed master, in the scope or not: every prop, whatever `properties` asks.
    pub complete: bool,
    /// Children left out by `depth`.
    pub omitted: usize,
    /// The page to print above it: set on the first node of the read directly under that page.
    pub page: Option<&'a Node>,
    /// Its place among the siblings printed above it, when it does not come after all of them.
    pub index: Option<usize>,
}

type Tree<'a> = Vec<(&'a Node, usize)>;

pub(super) fn items<'a>(source: &Source<'a>, fields: Vec<(String, Value)>) -> Vec<Item<'a>> {
    let s = source.snapshot;
    let keeps = |field: &str, id: &str| source.referenced.keeps_id(field, id);
    let tokens = s.tokens.iter().filter(|t| keeps("tokens", &t.id));
    let styles = s.styles.iter().filter(|x| keeps("styles", &x.id));
    let mut items: Vec<_> = aliases_last(tokens).into_iter().map(Item::Token).collect();
    items.extend(styles.map(Item::Style));
    items.extend(nodes(source).into_iter().map(Item::Node));
    let fields = fields.into_iter();
    items.extend(fields.map(|(field, item)| Item::Field(field, item)));
    items
}

/// The needed masters that are not listed in the scope, then the scope. A master in the scope
/// is defined where it stands, so no read has the same node twice.
fn nodes<'a>(source: &Source<'a>) -> Vec<Placed<'a>> {
    let depth = source.req.depth;
    let listed = |d: usize| depth.is_none_or(|max| d <= max);
    let within = source.ordered.iter().filter(|(_, d)| listed(*d)).copied();
    let within: Tree = within.collect();
    let trees = match source.req.instances.as_deref() {
        Some("expand") => Vec::new(),
        _ => definitions(source.authored, &within),
    };
    let listed_ids: HashSet<_> = within.iter().map(|(n, _)| n.id.as_str()).collect();
    let (inside, outside): (Vec<_>, Vec<_>) = trees
        .into_iter()
        .partition(|tree| listed_ids.contains(tree[0].0.id.as_str()));
    let inside: HashSet<_> = inside
        .iter()
        .flatten()
        .map(|(n, _)| n.id.as_str())
        .collect();

    let mut order = Order::new(source.authored, &outside);
    let mut place = |node: &'a Node, definition: bool, complete: bool, omitted: usize| Placed {
        node,
        definition,
        complete,
        omitted,
        page: order.page(node),
        index: order.index(node),
    };
    let mut out: Vec<_> = outside
        .iter()
        .flatten()
        .map(|(node, _)| place(node, true, true, 0))
        .collect();
    for (node, d) in source.ordered.iter().copied() {
        let complete = inside.contains(node.id.as_str());
        if listed(d) || complete {
            let omitted = match depth == Some(d) && !complete {
                true => source.index.child_count(&node.id),
                false => 0,
            };
            out.push(place(node, !listed(d), complete, omitted));
        }
    }
    out
}

/// Where the printed nodes stand in the project.
struct Order<'a> {
    index: &'a TreeIndex<'a>,
    /// Pages with a node printed directly under them.
    pages: HashSet<&'a str>,
    /// For each parent of a definition the places of its children, and those printed so far.
    /// Under any other parent the children are printed in order.
    parents: HashMap<&'a str, (HashMap<&'a str, usize>, Printed)>,
}

/// The places printed so far under one parent, as a Fenwick tree: each slot counts those of a
/// range that ends with it. Masters may come in any order and there may be very many.
struct Printed {
    counts: Vec<usize>,
    total: usize,
}

impl Printed {
    fn new(places: usize) -> Self {
        Self {
            counts: vec![0; places + 1],
            total: 0,
        }
    }

    /// Adds `place` and returns how many were printed before it.
    fn add(&mut self, place: usize) -> usize {
        let (mut before, mut at) = (0, place);
        while at > 0 {
            before += self.counts[at];
            at &= at - 1;
        }
        let mut at = place + 1;
        while at < self.counts.len() {
            self.counts[at] += 1;
            // The next range that holds `place`.
            at = (at | (at - 1)) + 1;
        }
        self.total += 1;
        before
    }
}

impl<'a> Order<'a> {
    fn new(index: &'a TreeIndex<'a>, definitions: &[Tree<'a>]) -> Self {
        let roots = definitions.iter().map(|tree| tree[0].0);
        let parents = roots.filter_map(|root| root.parent_id.as_deref());
        let parents = parents.collect::<BTreeSet<_>>().into_iter().map(|parent| {
            let children = index.children(parent).into_iter().enumerate();
            let places: HashMap<_, _> = children.map(|(at, node)| (node.id.as_str(), at)).collect();
            let printed = Printed::new(places.len());
            (parent, (places, printed))
        });
        Self {
            index,
            pages: HashSet::new(),
            parents: parents.collect(),
        }
    }

    fn page(&mut self, node: &'a Node) -> Option<&'a Node> {
        let page = self.index.get(node.parent_id.as_deref()?)?;
        (page.kind == NodeKind::Page && self.pages.insert(&page.id)).then_some(page)
    }

    fn index(&mut self, node: &Node) -> Option<usize> {
        let (places, printed) = self.parents.get_mut(node.parent_id.as_deref()?)?;
        let before = printed.add(*places.get(node.id.as_str())?);
        (before + 1 < printed.total).then_some(before)
    }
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

/// The tree of each master the listed nodes need, directly or through another master, once: a
/// master inside another needed one is part of that tree. In project order, except that a
/// master comes before the masters that use it.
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
    let nested: HashSet<&str> = trees
        .values()
        .flat_map(|tree| tree.iter().skip(1).map(|(n, _)| n.id.as_str()))
        .collect();
    trees.retain(|root, tree| !nested.contains(root) && !tree.is_empty());
    let mut trees: Vec<_> = trees.into_values().collect();
    trees.sort_by_cached_key(|tree| {
        let root = tree[0].0;
        let above = index.ancestors(&root.id, None).into_iter().chain([root]);
        above.map(|n| n.sort_key).collect::<Vec<_>>()
    });
    // The tree that defines each master, which may be nested in it.
    let owner: BTreeMap<&str, &Tree> = trees
        .iter()
        .flat_map(|tree| tree.iter().map(move |(n, _)| (n.id.as_str(), tree)))
        .collect();
    let needs = |tree: &'_ Tree<'a>| -> Vec<&Tree<'a>> {
        used(tree)
            .iter()
            .filter_map(|id| owner.get(id).copied())
            .collect()
    };
    let ordered = dependencies_first(trees.iter(), |tree| tree[0].0.id.as_str(), needs);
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
