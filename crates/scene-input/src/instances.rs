//! One expansion boundary shared by compute and reads. Persistence stays authored.
use crate::{Node, NodeKind, Result, StorageError, MAX_NODES};
use serde_json::Value;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};

pub(crate) const MAX_TREE_DEPTH: usize = 128;

/// Stored rows are trusted on scoped reads; malformed props must fail, never panic.
fn not_object() -> StorageError {
    StorageError::validation("props", "Properties must be an object")
}

/// Keys an `overrides.<descendantId>` patch may set on a master descendant. The keys that choose a
/// font and its size (`fontSize`, `lineHeight`, `fontId`, `fontWeight`, `fontStyle`) and the
/// position (`x`, `y`, also inside a `responsive` entry) stay master-only; what changes the setting
/// of that font (`fontFeatures`, `fontVariations`) does not, like `letterSpacing`. A `<nestedInstanceId>/<descendantId>`
/// target reaches through a nested instance (see [`expand`]).
pub const OVERRIDE_KEYS: &[&str] = &[
    "text",
    "fill",
    "visible",
    "styleId",
    "assetId",
    "adjust",
    "name",
    "stroke",
    "shadow",
    "effects",
    "blendMode",
    "mask",
    "isMask",
    "rotate",
    "flip",
    "repeat",
    "states",
    "opacity",
    "radius",
    "cornerSmoothing",
    "clip",
    "textDecoration",
    "textTransform",
    "textAlign",
    "letterSpacing",
    "fontFeatures",
    "fontVariations",
    "textWrap",
    "maxLines",
    "textOverflow",
    "width",
    "height",
    "minWidth",
    "maxWidth",
    "minHeight",
    "maxHeight",
    "layout",
    "responsive",
];
/// Keys an instance node may author; all but `componentId`, `overrides` and `slotId` (its
/// own placement in a slot) patch the expanded root (`stroke`, `layout` and `states`
/// merge, the rest, `responsive` included, replace).
pub const INSTANCE_KEYS: &[&str] = &[
    "componentId",
    "overrides",
    "slotId",
    "name",
    "x",
    "y",
    "width",
    "height",
    "minWidth",
    "maxWidth",
    "minHeight",
    "maxHeight",
    "visible",
    "theme",
    "fill",
    "stroke",
    "shadow",
    "effects",
    "blendMode",
    "mask",
    "isMask",
    "rotate",
    "flip",
    "repeat",
    "radius",
    "cornerSmoothing",
    "opacity",
    "states",
    "clip",
    "layout",
    "responsive",
];

/// Hands a nested instance the outer overrides addressed through it: a key
/// `<child>/<rest>` becomes `<rest>` among the nested instance's own overrides, and the
/// outer patch wins key by key. Deeper paths keep their tail for the next level.
fn pass_through(nested: &mut Node, child: &str, outer: &Value) -> Result<()> {
    let prefix = format!("{child}/");
    let through: serde_json::Map<String, Value> = outer
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(key, patch)| Some((key.strip_prefix(&prefix)?.to_owned(), patch.clone())))
        .collect();
    if through.is_empty() {
        return Ok(());
    }
    let props = nested.props.as_object_mut().ok_or_else(not_object)?;
    let mut own = props
        .get("overrides")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    crate::instance_paint::merge_overrides(&mut own, through);
    props.insert("overrides".into(), Value::Object(own));
    Ok(())
}

/// Expands references before resolving styles/tokens, preserving stable virtual IDs.
/// Virtual IDs join the instance path with `/` (`card/btn/label`); an override key uses the
/// same path below the instance (`btn/label`) to reach into nested instances.
pub fn expand(nodes: &[Node]) -> Result<Vec<Node>> {
    Ok(expand_placed(nodes)?.0)
}

/// [`expand`] and the ids of the slot content it placed under `<instanceId>/<slotId>`
/// (Task 59), as [`crate::slots::slot_content`] finds them.
pub(crate) fn expand_placed(nodes: &[Node]) -> Result<(Vec<Node>, HashSet<String>)> {
    if !nodes.iter().any(|n| n.kind == NodeKind::Instance) {
        return Ok((nodes.to_vec(), HashSet::new()));
    }
    let nodes: Vec<_> = nodes.iter().collect();
    let closure = Closure::new(&nodes);
    let content = crate::slots::slot_content(&closure, &nodes);
    let expanded = expand_skipping(&closure, &nodes, MAX_NODES, &content)?;
    Ok((expanded, content.into_iter().map(str::to_owned).collect()))
}

/// Authored lookups for expansion: a bounded closure or a revision-bound index.
/// Children must be returned in snapshot source order.
pub(crate) trait Lookup {
    fn node(&self, id: &str) -> Option<&Node>;
    fn children(&self, id: &str) -> Children<'_>;
}

/// Allocation-free child iteration over either lookup representation.
pub(crate) enum Children<'s> {
    Nodes(std::slice::Iter<'s, &'s Node>),
    Positions(std::slice::Iter<'s, usize>, &'s [Node]),
    Indexed(Box<dyn Iterator<Item = &'s Node> + 's>),
}

impl<'s> Iterator for Children<'s> {
    type Item = &'s Node;
    fn next(&mut self) -> Option<&'s Node> {
        match self {
            Self::Nodes(nodes) => nodes.next().copied(),
            Self::Positions(positions, nodes) => positions.next().map(|&i| &nodes[i]),
            Self::Indexed(nodes) => nodes.next(),
        }
    }
}

struct Closure<'a> {
    by_id: HashMap<&'a str, &'a Node>,
    children: HashMap<&'a str, Vec<&'a Node>>,
}

impl Lookup for Closure<'_> {
    fn node(&self, id: &str) -> Option<&Node> {
        self.by_id.get(id).copied()
    }
    fn children(&self, id: &str) -> Children<'_> {
        Children::Nodes(self.children.get(id).map_or([].iter(), |c| c.iter()))
    }
}

impl<'a> Closure<'a> {
    fn new(nodes: &[&'a Node]) -> Self {
        let by_id = nodes.iter().map(|&n| (n.id.as_str(), n)).collect();
        let mut children: HashMap<&str, Vec<&Node>> = HashMap::new();
        for &node in nodes {
            if let Some(parent) = node.parent_id.as_deref() {
                children.entry(parent).or_default().push(node);
            }
        }
        Self { by_id, children }
    }
}

/// Expand `selected` in order, failing past `limit` nodes. Any lookup that resolves
/// every reachable master and its complete subtree produces the same output as the
/// full expansion. Slot content (an instance's placed children and their subtrees) is
/// emitted where its slot is expanded, so the loop skips it: every node appears once.
pub(crate) fn expand_with(
    lookup: &impl Lookup,
    selected: &[&Node],
    limit: usize,
) -> Result<Vec<Node>> {
    let content = crate::slots::slot_content(lookup, selected);
    expand_skipping(lookup, selected, limit, &content)
}

fn expand_skipping(
    lookup: &impl Lookup,
    selected: &[&Node],
    limit: usize,
    content: &HashSet<&str>,
) -> Result<Vec<Node>> {
    let mut out = Vec::new();
    let expander = Expander::new(lookup, limit, None);
    for &node in selected {
        if !content.contains(node.id.as_str()) {
            expander.node(node.clone(), 0, &mut out)?;
        }
    }
    Ok(out)
}

/// What a pruned expansion keeps: the authored nodes it walks through (`path`: slot
/// content and master descendants by their authored ids) and the instances it expands
/// whole, with their slot content. Every other child is skipped, never expanded.
pub(crate) struct Prune {
    pub path: HashSet<String>,
    pub whole: HashSet<String>,
}

/// The expansion of one authored `instance` restricted to `prune`: node for node a
/// subsequence of its full expansion, so a stored defect off the kept nodes cannot fail it.
pub(crate) fn expand_pruned(
    lookup: &impl Lookup,
    instance: &Node,
    limit: usize,
    prune: &Prune,
) -> Result<Vec<Node>> {
    let mut out = Vec::new();
    Expander::new(lookup, limit, Some(prune)).node(instance.clone(), 0, &mut out)?;
    Ok(out)
}

struct Expander<'l, L> {
    lookup: &'l L,
    limit: usize,
    prune: Option<&'l Prune>,
    /// Inside an instance of `Prune::whole`: nothing is skipped.
    whole: Cell<bool>,
}

impl<'l, L> Expander<'l, L> {
    fn new(lookup: &'l L, limit: usize, prune: Option<&'l Prune>) -> Self {
        Self {
            lookup,
            limit,
            prune,
            whole: Cell::new(false),
        }
    }

    /// Whether a pruned expansion skips the child with authored id `id`.
    fn skips(&self, id: &str) -> bool {
        self.prune
            .is_some_and(|prune| !self.whole.get() && !prune.path.contains(id))
    }
}

/// One instance expansion: its master, the virtual id prefix and the overrides.
struct Scope<'a> {
    master: &'a str,
    prefix: &'a str,
    overrides: &'a Value,
}

impl<L: Lookup> Expander<'_, L> {
    fn node(&self, node: Node, depth: usize, out: &mut Vec<Node>) -> Result<()> {
        if out.len() >= self.limit {
            return Err(StorageError::new(
                "INSTANCE_LIMIT",
                &format!("Expanded project exceeds {} nodes", self.limit),
            ));
        }
        if node.kind != NodeKind::Instance {
            out.push(node);
            return Ok(());
        }
        if depth >= 8 {
            return Err(StorageError::new(
                "INSTANCE_DEPTH",
                "Component nesting exceeds 8",
            ));
        }
        let master = node.props["componentId"]
            .as_str()
            .and_then(|id| self.lookup.node(id))
            .filter(|n| n.is_component_master())
            .ok_or_else(|| {
                StorageError::validation(
                    "props.componentId",
                    "Expected a component frame or vector",
                )
            })?;
        // An instance of an icon is one vector, not a frame around one.
        let mut root = node.clone();
        root.kind = master.kind.clone();
        root.props = crate::instance_paint::instance_root_props(&master.props, &node.props)
            .ok_or_else(not_object)?;
        out.push(root);
        let scope = Scope {
            master: &master.id,
            prefix: &node.id,
            overrides: &node.props["overrides"],
        };
        let enter = !self.whole.get()
            && self
                .prune
                .is_some_and(|prune| prune.whole.contains(&node.id));
        self.whole.set(self.whole.get() || enter);
        let result = self.descendants(&master.id, &node.id, &scope, (depth + 1, 1), out);
        if enter {
            self.whole.set(false);
        }
        result
    }

    fn descendants(
        &self,
        source: &str,
        parent: &str,
        scope: &Scope,
        (depth, level): (usize, usize),
        out: &mut Vec<Node>,
    ) -> Result<()> {
        // A validated master subtree is at most 128 levels deep; deeper walks
        // can only come from a cycle or corrupt stored rows.
        if level > MAX_TREE_DEPTH {
            return Err(too_deep());
        }
        let (prefix, overrides) = (scope.prefix, scope.overrides);
        for child in self.lookup.children(source) {
            if self.skips(&child.id) {
                continue;
            }
            let mut virtual_node = child.clone();
            virtual_node.id = format!("{prefix}/{}", child.id);
            virtual_node.parent_id = Some(parent.into());
            if let Some(patch) = overrides.get(&child.id).and_then(Value::as_object) {
                virtual_node.props.as_object().ok_or_else(not_object)?;
                crate::instance_paint::merge_props(&mut virtual_node.props, patch);
            }
            let id = virtual_node.id.clone();
            let nested = virtual_node.kind == NodeKind::Instance;
            if nested {
                pass_through(&mut virtual_node, &child.id, overrides)?;
            }
            self.node(virtual_node, depth, out)?;
            if !nested {
                self.descendants(&child.id, &id, scope, (depth, level + 1), out)?;
            }
            if crate::slots::is_slot(child)
                && crate::slots::slot_master(|id| self.lookup.node(id), &child.id)
                    == Some(scope.master)
            {
                self.fill(prefix, &child.id, &id, depth, out)?;
            }
        }
        Ok(())
    }

    /// Emits the children of `instance` placed in slot `slot` under its virtual node
    /// `parent`, each with its authored subtree and ids. An instance in slot content
    /// expands one nesting level below the instance whose slot it fills.
    fn fill(
        &self,
        instance: &str,
        slot: &str,
        parent: &str,
        depth: usize,
        out: &mut Vec<Node>,
    ) -> Result<()> {
        for child in self.lookup.children(instance) {
            if crate::slots::slot_id(child) == Some(slot) && !self.skips(&child.id) {
                let mut placed = child.clone();
                placed.parent_id = Some(parent.into());
                self.authored(placed, (depth, 1), out)?;
            }
        }
        Ok(())
    }

    /// `node` and its authored descendants; an instance among them expands instead.
    fn authored(
        &self,
        node: Node,
        (depth, level): (usize, usize),
        out: &mut Vec<Node>,
    ) -> Result<()> {
        if level > MAX_TREE_DEPTH {
            return Err(too_deep());
        }
        let id = node.id.clone();
        let instance = node.kind == NodeKind::Instance;
        self.node(node, depth, out)?;
        if !instance {
            for child in self.lookup.children(&id) {
                if !self.skips(&child.id) {
                    self.authored(child.clone(), (depth, level + 1), out)?;
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn too_deep() -> StorageError {
    StorageError::validation("parentId", "Tree exceeds maximum depth 128")
}
