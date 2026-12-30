//! Which node a `pattern` paint may repeat, checked on the result of a batch: one of the same root
//! frame, in a component one of that component, not the node itself or one around it, and no chain
//! of patterns that needs itself. Checked per root frame with its instances expanded, as a scene
//! draws it, so that overrides count. What a `repeat` may do ([`super::copies`]) is checked with it.
use super::{copies, Candidate, Lookup};
use crate::instances::{expand_with, Children, Lookup as Expansion};
use crate::patterns::{each, has_pattern, meant, painted};
use crate::{error::*, suggest_among, Node};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Patterns whose nodes have patterns themselves: as deep as components nest.
const MAX_CHAIN: usize = 8;

impl Candidate {
    /// Every root frame; nothing to check in a project without patterns and repeats. Ends early once `go_on` is
    /// false.
    pub(super) fn validate_patterns(&self, go_on: &dyn Fn() -> bool) -> Result<()> {
        let has = |n: &Node| has_pattern(&n.props) || copies::has_repeat(&n.props);
        let has_some = || self.nodes.values().any(has) || in_a_style(self);
        if !go_on() || !has_some() {
            return Ok(());
        }
        let lookup = super::indexed_lookup::IndexedCandidate::new(self);
        let nodes = self.nodes.values();
        let roots = nodes.filter(|n| is_root(self, n)).map(|n| n.id.as_str());
        check(&lookup, roots.take_while(|_| go_on()), crate::MAX_NODES)
    }
}

/// The key of [`super::reference_keys`] that every node with a pattern has.
pub(super) const KEY: &str = "paint:pattern";

/// Whether a style of the project is a pattern or has one.
fn in_a_style(lookup: &dyn Lookup) -> bool {
    lookup.styles().any(|style| has_pattern(&style.value))
}

fn is_root(lookup: &dyn Lookup, n: &Node) -> bool {
    let parent = n.parent_id.as_deref().and_then(|id| lookup.node(id));
    parent.is_some_and(|parent| parent.parent_id.is_none())
}

/// Checks the root frames around `changed`, nodes that may be gone, in either revision.
pub(super) fn check_around<'a>(
    before: &dyn Lookup,
    after: &dyn Lookup,
    changed: impl Iterator<Item = &'a str>,
    max_nodes: usize,
) -> Result<()> {
    let mut keys = [KEY, copies::KEY].into_iter();
    if keys.all(|key| after.referencing(key).is_empty()) && !in_a_style(after) {
        return Ok(());
    }
    let mut roots = BTreeSet::new();
    for id in changed {
        for view in [before, after] {
            let mut current = view.node(id);
            for _ in 0..=crate::instances::MAX_TREE_DEPTH {
                let Some(node) = current else { break };
                if is_root(view, node) {
                    roots.insert(node.id.as_str());
                    break;
                }
                current = node.parent_id.as_deref().and_then(|id| view.node(id));
            }
        }
    }
    check(after, roots.into_iter(), max_nodes)
}

fn check<'a>(
    lookup: &dyn Lookup,
    roots: impl Iterator<Item = &'a str>,
    max_nodes: usize,
) -> Result<()> {
    for root in roots.filter_map(|id| lookup.node(id)) {
        let mut authored = Vec::new();
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            authored.push(node);
            pending.extend(lookup.children(&node.id).into_iter().rev());
        }
        let nodes = expand_with(&Authored(lookup), &authored, max_nodes)?;
        copies::check(&nodes)?;
        Frame::new(lookup, &nodes).check()?;
    }
    Ok(())
}

struct Authored<'a>(&'a dyn Lookup);

impl Expansion for Authored<'_> {
    fn node(&self, id: &str) -> Option<&Node> {
        self.0.node(id)
    }
    fn children(&self, id: &str) -> Children<'_> {
        Children::Indexed(Box::new(self.0.children(id).into_iter()))
    }
}

/// One root frame as it is drawn.
struct Frame<'a> {
    lookup: &'a dyn Lookup,
    nodes: &'a [Node],
    by_id: HashMap<&'a str, &'a Node>,
}

/// A pattern: the node that has it, where, and the node it repeats.
struct Use<'a> {
    user: &'a Node,
    at: String,
    source: String,
}

impl<'a> Frame<'a> {
    fn new(lookup: &'a dyn Lookup, nodes: &'a [Node]) -> Self {
        let by_id = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
        Self {
            lookup,
            nodes,
            by_id,
        }
    }

    /// `node`, its parent and so on.
    fn upward(&self, node: &'a Node) -> impl Iterator<Item = &'a Node> + use<'_, 'a> {
        let parent = |node: &&'a Node| {
            let parent = node.parent_id.as_deref()?;
            self.by_id.get(parent).copied()
        };
        std::iter::successors(Some(node), parent).take(self.nodes.len())
    }

    fn check(&self) -> Result<()> {
        let mut uses = Vec::new();
        for user in self.nodes {
            for (at, named) in self.patterns(user) {
                let source = self.source(user, &at, &named)?;
                uses.push(Use { user, at, source });
            }
        }
        self.check_chains(&uses)
    }

    /// Where `node` has patterns, in its styles too, and the nodes they name.
    fn patterns(&self, node: &Node) -> Vec<(String, String)> {
        let mut found = Vec::new();
        for (key, value) in painted(&node.props) {
            each(value, key, &mut |at, id| {
                found.push((at.to_owned(), id.to_owned()));
            });
            let mut styles = Vec::new();
            style_ids(value, key, &mut styles);
            for (at, id) in styles {
                self.of_style(id, &at, &mut found);
            }
        }
        if let Some(id) = node.props.get("styleId").and_then(Value::as_str) {
            if node.props.get("fill").is_none() {
                self.of_style(id, "styleId", &mut found);
            }
        }
        found
    }

    fn of_style(&self, id: &str, at: &str, found: &mut Vec<(String, String)>) {
        let Some(style) = self.lookup.style(id) else {
            return;
        };
        let paint = match style.kind.as_str() {
            "fill" => &style.value,
            _ => &style.value["fill"],
        };
        each(paint, "", &mut |_, id| {
            found.push((at.to_owned(), id.to_owned()));
        });
    }

    /// The node that `user` repeats, which it names as `named`.
    fn source(&self, user: &'a Node, at: &str, named: &str) -> Result<String> {
        let bad = |message: &str| Err(error(user, at, message));
        let Some(source) = meant(&user.id, named, |id| self.by_id.contains_key(id)) else {
            if self.lookup.node(named).is_some() {
                let what = match at.ends_with("styleId") {
                    true => "a style with a pattern serves the root frame of its node alone, so give this one the paint itself",
                    false => "a pattern repeats a node of its own one, so copy it there (duplicate_subtree)",
                };
                return bad(&format!("`{named}` is in another root frame; {what}"));
            }
            // Virtual nodes cannot be named.
            let known = self.nodes.iter().map(|n| n.id.as_str());
            let known = known.filter(|id| !id.contains('/') && *id != user.id);
            let near = suggest_among(named, known);
            let help = near.map_or(String::new(), |near| format!("; did you mean `{near}`?"));
            let message = format!("Node `{named}` does not exist, and a pattern needs it{help}");
            let mut error = error(user, at, &message);
            error.node_context().suggestion = near.map(Into::into);
            return Err(error);
        };
        if self.upward(user).any(|node| node.id == source) {
            return bad(&format!(
                "`{named}` is the node itself or one around it: a pattern repeats another node"
            ));
        }
        let is_mask =
            |node: &&&Node| !matches!(node.props.get("isMask"), None | Some(Value::Bool(false)));
        if self.by_id.get(source.as_str()).filter(is_mask).is_some() {
            return bad(&format!(
                "`{named}` is a mask, which is not drawn itself; a pattern repeats a node without isMask"
            ));
        }
        // Not the copy of one that an instance has: that has no instances.
        let is_component =
            |node: &&Node| node.props.get("component").is_some() && !node.id.contains('/');
        if let Some(component) = self.upward(user).find(is_component) {
            let within = |node: &'a Node| self.upward(node).any(|node| node.id == component.id);
            if !self.by_id.get(source.as_str()).is_some_and(|n| within(n)) {
                return bad(&format!("`{named}` is outside component `{}`, so its instances would not have it; move or copy it into the component", component.id));
            }
        }
        Ok(source)
    }

    /// No node that is repeated needs itself, through the patterns in it.
    fn check_chains(&self, uses: &[Use<'a>]) -> Result<()> {
        // By repeated node, the uses in it.
        let mut within: BTreeMap<&str, Vec<&Use<'a>>> = BTreeMap::new();
        for one in uses {
            within.entry(&one.source).or_default();
        }
        for one in uses {
            for node in self.upward(one.user) {
                if let Some(uses) = within.get_mut(node.id.as_str()) {
                    uses.push(one);
                }
            }
        }
        let mut lengths = HashMap::new();
        for one in uses {
            chain(one, &within, &mut Vec::new(), &mut lengths)?;
        }
        Ok(())
    }
}

/// How many patterns `one` takes, itself one of them; `open` are the repeated nodes it is in.
fn chain<'u>(
    one: &'u Use<'_>,
    within: &BTreeMap<&str, Vec<&'u Use<'_>>>,
    open: &mut Vec<&'u str>,
    lengths: &mut HashMap<&'u str, usize>,
) -> Result<usize> {
    let source = one.source.as_str();
    if let Some(from) = open.iter().position(|id| *id == source) {
        let around = [&open[from..], &[source]].concat().join("` → `");
        let message = format!("These patterns need themselves: `{around}`");
        return Err(error(one.user, &one.at, &message));
    }
    if let Some(length) = lengths.get(source) {
        return Ok(*length);
    }
    let too_long = || {
        let message = format!("Patterns of patterns are at most {MAX_CHAIN} deep");
        error(one.user, &one.at, &message)
    };
    if open.len() >= MAX_CHAIN {
        return Err(too_long());
    }
    open.push(source);
    let mut length = 1;
    for next in within.get(source).into_iter().flatten() {
        length = length.max(1 + chain(next, within, open, lengths)?);
    }
    open.pop();
    if length > MAX_CHAIN {
        return Err(too_long());
    }
    lengths.insert(source, length);
    Ok(length)
}

fn error(user: &Node, at: &str, message: &str) -> StorageError {
    // A style names it for the node.
    let field = match at.ends_with("styleId") {
        true => at.to_owned(),
        false => format!("{at}.nodeId"),
    };
    StorageError::validation(&field, message).on_node(&user.id, user.kind.as_str())
}

/// The styles that something in `value` names.
fn style_ids<'v>(value: &'v Value, at: &str, found: &mut Vec<(String, &'v str)>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                let at = format!("{at}.{key}");
                match value.as_str().filter(|_| key == "styleId") {
                    Some(id) => found.push((at, id)),
                    None => style_ids(value, &at, found),
                }
            }
        }
        Value::Array(items) => {
            for (i, value) in items.iter().enumerate() {
                style_ids(value, &format!("{at}[{i}]"), found);
            }
        }
        _ => {}
    }
}
