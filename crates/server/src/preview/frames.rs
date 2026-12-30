//! Which root frames a batch changed, so its preview shows what was written: the frames that
//! hold a changed node before or after the commit, then the frames that show one through a
//! component master, a style or a token.
use fagent_storage::{
    read_scope::{references_of, ScopedSnapshot},
    Node, NodeKind, Result, SharedSnapshot,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Root frames of `after` that `ids` (a commit's `changedIds`) changed, most telling first:
/// screens holding a changed node, screens showing one by reference, component masters, each
/// group in document order. An ID may name a node, a token and a style at once, so
/// comparing with `before`, the exact revision under `after`, tells which of them changed.
/// Without it every one of them counts, and a frame that only lost nodes is not found.
pub(super) fn changed(
    before: Option<&SharedSnapshot>,
    after: &SharedSnapshot,
    ids: &[String],
) -> Result<Vec<String>> {
    let old = before.map(SharedSnapshot::scoped).transpose()?;
    let mut walk = Walk {
        after,
        now: after.scoped()?,
        seen: HashSet::new(),
        frames: HashMap::new(),
        queue: Vec::new(),
        built_on: None,
    };
    let (values, old_values) = (Values::of(after), before.map(Values::of));
    for id in ids {
        let (was, is) = (old.as_ref().and_then(|old| old.node(id)), walk.now.node(id));
        if !looks_the_same(was, is, &walk.now) {
            if let (Some(old), Some(_)) = (&old, was) {
                walk.climb(Tree::Before(old), id, true);
            }
            walk.climb(Tree::After, id, true);
        }
        for (kind, now, was) in [
            (
                "token",
                &values.tokens,
                old_values.as_ref().map(|v| &v.tokens),
            ),
            (
                "style",
                &values.styles,
                old_values.as_ref().map(|v| &v.styles),
            ),
        ] {
            let value = now.get(id.as_str());
            if value.is_some() && was.and_then(|was| was.get(id.as_str())) != value {
                walk.queue.push(format!("{kind}:{id}"));
            }
        }
    }
    while let Some(key) = walk.queue.pop() {
        if walk.seen.insert(key.clone()) {
            walk.follow(&key);
        }
    }
    Ok(walk.ordered())
}

/// A node that is as it was, so its ID is that of something else that changed, or a page's
/// child whose only change is its number: a frame was added or moved next to it.
fn looks_the_same(was: Option<&Node>, is: Option<&Node>, now: &ScopedSnapshot<'_>) -> bool {
    let (Some(was), Some(is)) = (was, is) else {
        return false;
    };
    let on_page = || parent(now, is).is_some_and(|parent| parent.kind == NodeKind::Page);
    was.parent_id == is.parent_id
        && was.kind == is.kind
        && was.props == is.props
        && (was.sort_key == is.sort_key || on_page())
}

/// Token and style values by ID, to tell a changed value from one written again.
struct Values<'a> {
    tokens: HashMap<&'a str, &'a Value>,
    styles: HashMap<&'a str, &'a Value>,
}

impl<'a> Values<'a> {
    fn of(shared: &'a SharedSnapshot) -> Self {
        let (tokens, styles) = (&shared.snapshot.tokens, &shared.snapshot.styles);
        Self {
            tokens: tokens.iter().map(|t| (t.id.as_str(), &t.value)).collect(),
            styles: styles.iter().map(|s| (s.id.as_str(), &s.value)).collect(),
        }
    }
}

fn parent<'a>(tree: &ScopedSnapshot<'a>, node: &Node) -> Option<&'a Node> {
    node.parent_id.as_deref().and_then(|id| tree.node(id))
}

enum Tree<'t, 'a> {
    Before(&'t ScopedSnapshot<'a>),
    After,
}

struct Walk<'a> {
    after: &'a SharedSnapshot,
    now: ScopedSnapshot<'a>,
    /// Reference keys already followed.
    seen: HashSet<String>,
    /// Root frames found, and whether they hold a changed node themselves.
    frames: HashMap<String, bool>,
    /// `component:`, `style:` and `token:` keys whose users are still to be found.
    queue: Vec<String>,
    /// For each token and style, the tokens and styles built on it; made when the first is followed.
    built_on: Option<HashMap<String, Vec<String>>>,
}

impl Walk<'_> {
    /// Marks the root frame above `id` and queues every ancestor that may be a master.
    /// Stored rows may hold a cycle, so the walk takes at most one step per node.
    fn climb(&mut self, tree: Tree<'_, '_>, id: &str, direct: bool) {
        let tree = match &tree {
            Tree::Before(old) => *old,
            Tree::After => &self.now,
        };
        let mut node = tree.node(id);
        for _ in 0..=tree.node_count() {
            let Some(current) = node else { return };
            if current.props.get("component").is_some() {
                self.queue.push(format!("component:{}", current.id));
            }
            node = parent(tree, current);
            if current.kind == NodeKind::Frame && node.is_some_and(|n| n.kind == NodeKind::Page) {
                *self.frames.entry(current.id.clone()).or_default() |= direct;
                return;
            }
        }
    }

    /// Finds what shows `key`: nodes, and for a token or a style the tokens and styles built on it.
    fn follow(&mut self, key: &str) {
        let after = self.after;
        for user in after.indexes.reference_users(key) {
            self.climb(Tree::After, user, false);
        }
        if !key.starts_with("component:") {
            let built_on = self.built_on.get_or_insert_with(|| built_on(after));
            // Taken out: a key is followed once.
            self.queue.extend(built_on.remove(key).unwrap_or_default());
        }
    }

    /// The found frames that still are root frames, in the order [`changed`] promises.
    fn ordered(&self) -> Vec<String> {
        let mut groups: [Vec<String>; 3] = Default::default();
        for page in sorted(self.now.roots()) {
            for node in sorted(self.now.children(&page.id)) {
                let Some(direct) = self.frames.get(&node.id) else {
                    continue;
                };
                let group = match (node.props.get("component"), direct) {
                    (Some(_), _) => 2,
                    (None, false) => 1,
                    (None, true) => 0,
                };
                groups[group].push(node.id.clone());
            }
        }
        groups.concat()
    }
}

/// The tokens and styles that refer to each token and style, by key.
fn built_on(shared: &SharedSnapshot) -> HashMap<String, Vec<String>> {
    let (tokens, styles) = (&shared.snapshot.tokens, &shared.snapshot.styles);
    let tokens = tokens.iter().map(|t| ("token", &t.id, &t.value));
    let styles = styles.iter().map(|s| ("style", &s.id, &s.value));
    let mut users: HashMap<String, Vec<String>> = HashMap::new();
    for (kind, id, value) in tokens.chain(styles) {
        for key in references_of(value) {
            users.entry(key).or_default().push(format!("{kind}:{id}"));
        }
    }
    users
}

fn sorted<'a>(nodes: impl Iterator<Item = &'a Node>) -> Vec<&'a Node> {
    let mut nodes: Vec<_> = nodes.collect();
    nodes.sort_by(|a, b| (a.sort_key, &a.id).cmp(&(b.sort_key, &b.id)));
    nodes
}

#[cfg(test)]
#[path = "frames_tests.rs"]
mod tests;
