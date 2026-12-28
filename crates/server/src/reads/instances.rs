//! Reference contexts keep definitions once, and authored instances as references whose
//! only authored children are their slot content.
use super::{index::TreeIndex, path_data, viewports::Computed};
use fagent_storage::{Node, NodeKind, Snapshot};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Definitions remain self-contained even when every instance overrides a resource.
pub(super) fn definition_nodes<'a>(s: &'a Snapshot, scope: &[(&Node, usize)]) -> Vec<&'a Node> {
    definition_nodes_indexed(&TreeIndex::new(&s.nodes), scope)
}

pub(super) fn definition_nodes_indexed<'a>(
    index: &TreeIndex<'a>,
    scope: &[(&Node, usize)],
) -> Vec<&'a Node> {
    let mut needed = BTreeSet::new();
    let mut nodes = BTreeMap::new();
    let mut pending: Vec<_> = scope
        .iter()
        .filter_map(|(n, _)| n.typed_props().component_id())
        .collect();
    if pending.is_empty() {
        return Vec::new();
    }
    while let Some(id) = pending.pop() {
        if !needed.insert(id) {
            continue;
        }
        let tree = index.preorder(Some(id));
        for (node, _) in &tree {
            if let Some(id) = node.typed_props().component_id() {
                pending.push(id);
            }
            nodes.insert(node.id.as_str(), *node);
        }
    }
    nodes.into_values().collect()
}

pub(super) fn definitions(
    s: &Snapshot,
    scope: &[(&Node, usize)],
    depth: Option<usize>,
    resolved: &HashMap<&str, &Node>,
    compact: bool,
    states: bool,
    properties: Option<&Vec<String>>,
) -> Vec<(String, Value)> {
    definitions_indexed(
        &TreeIndex::new(&s.nodes),
        scope,
        depth,
        resolved,
        compact,
        states,
        properties,
    )
}

/// One `components` page entry (`{name, rootId, nodes}`) per master a context needs, in root
/// ID order. Needed are the masters of instances at most `depth` levels below the scope root
/// (every instance without `depth`), plus every master nested inside those, because a
/// definition's own instance leaves name them. Definitions have every prop whatever `properties`
/// asks for, only the path data of vectors needs it. Entries page with the read's cursor like nodes
/// and resources, so no single response has to hold every definition.
pub(super) fn definitions_indexed(
    index: &TreeIndex,
    scope: &[(&Node, usize)],
    depth: Option<usize>,
    resolved: &HashMap<&str, &Node>,
    compact: bool,
    states: bool,
    properties: Option<&Vec<String>>,
) -> Vec<(String, Value)> {
    let within: Vec<_> = scope
        .iter()
        .filter(|(_, d)| depth.is_none_or(|max| *d <= max))
        .copied()
        .collect();
    let definitions = definition_nodes_indexed(index, &within);
    let mut components = Vec::new();
    for root in definitions
        .iter()
        .filter(|n| n.props.get("component").is_some())
    {
        let id = root.id.as_str();
        let tree = index.preorder(Some(id));
        let nodes: Vec<_> = tree
            .iter()
            .map(|(n, _)| {
                let mut value = json!(n);
                if let Some(resolved) = resolved.get(n.id.as_str()) {
                    value["effectiveTheme"] = resolved.props["effectiveTheme"].clone();
                    if states {
                        if let Some(states) = super::states::differing(&resolved.props, &n.kind) {
                            value["resolvedStates"] = states;
                        }
                    }
                    let mut props = resolved.props.clone();
                    props.as_object_mut().unwrap().remove("effectiveTheme");
                    value["resolvedProps"] =
                        super::compact::resolved_props(compact, &n.props, props);
                }
                path_data::omit(&mut value, n, properties);
                value
            })
            .collect();
        components.push((
            "components".to_owned(),
            json!({"name":root.props["component"]["name"],"rootId":id,"nodes":nodes}),
        ));
    }
    components
}

/// The virtual nodes of instance `node` in preorder; slot content keeps its authored IDs and
/// is not among them.
pub(super) fn virtual_nodes<'a>(node: &Node, expanded: &TreeIndex<'a>) -> Vec<(&'a Node, usize)> {
    let prefix = format!("{}/", node.id);
    let mut nodes = expanded.preorder(Some(&node.id));
    nodes.retain(|(child, _)| child.id.starts_with(&prefix));
    nodes
}

pub(super) fn reference(
    node: &Node,
    value: &mut Value,
    expanded: &TreeIndex,
    computed: Option<&Computed>,
) {
    if node.kind != NodeKind::Instance {
        return;
    }
    value["componentId"] = node.props["componentId"].clone();
    // Virtual nodes only: slot content (authored ids) is listed as authored children.
    let virtual_nodes = virtual_nodes(node, expanded);
    value["childCount"] = json!(virtual_nodes.len());
    if let Some(overrides) = node.props.get("overrides") {
        value["overrides"] = overrides.clone();
    }
    // Resolved master properties belong in its definition, not repeated per reference.
    value.as_object_mut().unwrap().remove("resolvedProps");
    if let Some(computed) = computed {
        let children: BTreeMap<_, _> = virtual_nodes
            .iter()
            .map(|(child, _)| (child.id.clone(), json!({"bounds":computed.bounds.get(&child.id),"lines":computed.lines.get(&child.id)}))).collect();
        value["computed"] = json!({"bounds":computed.bounds.get(&node.id),"children":children});
    }
}
