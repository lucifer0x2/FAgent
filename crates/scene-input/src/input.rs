//! Assemble the compute boundary without transport URLs or resource I/O.
use crate::{
    check_viewport, resolved_expanded_nodes, Node, NodeKind, Result, Snapshot, StorageError,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// Most nodes one frame draws, itself and hidden ones included.
pub(crate) const MAX_FRAME_NODES: usize = 2048;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneOptions {
    pub frame_id: String,
    pub width: f64,
    pub height: f64,
    pub theme: String,
    pub state: String,
}

/// One theme's resolved and expanded nodes, indexed once so several frames share a pass.
pub struct ResolvedNodes {
    all: Vec<Node>,
    first: HashMap<String, usize>,
    children: HashMap<String, Vec<usize>>,
}

impl ResolvedNodes {
    pub fn new(snapshot: &Snapshot, theme: &str) -> Result<Self> {
        let all = resolved_expanded_nodes(snapshot, theme)?;
        Ok(Self::from_nodes(all))
    }

    /// Index an already resolved scoped closure, retaining stable input order.
    pub fn from_nodes(all: Vec<Node>) -> Self {
        let mut first = HashMap::new();
        let mut children: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, node) in all.iter().enumerate() {
            first.entry(node.id.clone()).or_insert(index);
            if let Some(parent) = &node.parent_id {
                children.entry(parent.clone()).or_default().push(index);
            }
        }
        // Stable: equal sort keys keep their resolved order, as before indexing.
        for list in children.values_mut() {
            list.sort_by_key(|&index| all[index].sort_key);
        }
        Self {
            all,
            first,
            children,
        }
    }

    /// A node by its ID; virtual instance children have IDs such as `card/title`.
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.first.get(id).map(|&index| &self.all[index])
    }

    /// `id` and its descendants in sibling order (pre-order). Iterative, and each node is
    /// taken once, so a corrupt tree can neither recurse without bound nor loop.
    fn collect(&self, id: &str, out: &mut Vec<Node>) {
        let mut taken = HashSet::new();
        let mut pending: Vec<usize> = self.first.get(id).copied().into_iter().collect();
        while let Some(index) = pending.pop() {
            if !taken.insert(index) {
                continue;
            }
            let node = &self.all[index];
            out.push(node.clone());
            let children = self.children.get(&node.id).into_iter().flatten().rev();
            pending.extend(children.filter_map(|&child| self.first.get(&self.all[child].id)));
        }
    }
}

/// Resolve one authored revision into the existing schema-1 layout JSON contract.
/// Resource manifests contain `url: ""`: callers attach their controlled transport
/// URLs after preparation. Keeping JSON also preserves all resolved properties
/// (including interaction states) at the existing layout boundary.
pub fn make_input(snapshot: &Snapshot, options: &SceneOptions) -> Result<Value> {
    make_input_with_scale(snapshot, options, 1.0)
}

/// Prepare a native render request using its output scale for the pixel budget.
pub fn make_input_with_scale(
    snapshot: &Snapshot,
    options: &SceneOptions,
    scale: f64,
) -> Result<Value> {
    check_viewport(options.width, options.height, scale)?;
    let resolved = ResolvedNodes::new(snapshot, &options.theme)?;
    frame_input(snapshot, &resolved, options)
}

/// The layout input of one frame from nodes already resolved for `options.theme`.
/// Callers check the viewport budget for their own output scale first.
pub fn frame_input(
    snapshot: &Snapshot,
    resolved: &ResolvedNodes,
    options: &SceneOptions,
) -> Result<Value> {
    if !resolved
        .first
        .get(&options.frame_id)
        .is_some_and(|&index| resolved.all[index].kind == NodeKind::Frame)
    {
        return Err(invalid("frameId must identify a frame"));
    }
    let mut nodes = Vec::new();
    resolved.collect(&options.frame_id, &mut nodes);
    // A page child (root frame, master or page-level instance) is a scene root whose
    // box is the viewport: its own list never applies, as in validation. A nested frame
    // rendered alone applies its list like every descendant.
    let page_child = nodes[0].parent_id.as_ref().is_some_and(|parent| {
        (resolved.first.get(parent))
            .is_some_and(|&index| resolved.all[index].kind == NodeKind::Page)
    });
    // A frame scene is standalone; its authored parent is outside the input.
    nodes[0].parent_id = None;
    crate::patterns::place(&mut nodes);
    for (index, node) in nodes.iter_mut().enumerate() {
        if let Some(props) = node.props.as_object_mut() {
            let applies = index > 0 || !page_child;
            crate::responsive::apply(props, applies.then_some(options.width));
        }
    }
    if nodes.len() > MAX_FRAME_NODES {
        return Err(too_many_nodes());
    }
    let fonts_used: HashSet<_> = nodes
        .iter()
        .filter(|n| n.kind == NodeKind::Text)
        .map(|n| n.props["fontId"].as_str().unwrap_or("font_bundled"))
        .collect();
    let mut assets_used = HashSet::new();
    for (key, value) in nodes.iter().filter_map(|n| n.props.as_object()).flatten() {
        match key.as_str() {
            "assetId" => assets_used.extend(value.as_str()),
            // Only the state that is drawn; there is none for `default`.
            "states" => assets_used.extend(asset_ids(&value[&options.state])),
            _ => assets_used.extend(asset_ids(value)),
        }
    }
    let fonts: Vec<_> = snapshot
        .fonts
        .iter()
        .filter(|f| fonts_used.contains(f.id.as_str()))
        .map(|f| {
            json!({"id":f.id,"family":f.family,"hash":f.content_hash,
            "url":"","weight":f.weight,"style":f.style})
        })
        .collect();
    let assets: Vec<_> = snapshot
        .assets
        .iter()
        .filter(|a| assets_used.contains(a.id.as_str()))
        .map(|a| json!({"id":a.id,"hash":a.content_hash,"url":"","mediaType":a.media_type}))
        .collect();
    // A hug-height scene root ignores the viewport height; one value keeps inputs equal.
    let height = if root_hugs_height(&nodes[0].props, options.width) {
        1.0
    } else {
        options.height
    };
    Ok(
        json!({"schemaVersion":1,"projectId":snapshot.project_id,"revision":snapshot.revision,
        "frameId":options.frame_id,"viewport":{"width":options.width,"height":height},
        "theme":options.theme,"state":options.state,"nodes":nodes,"fonts":fonts,"assets":assets}),
    )
}

/// Every asset that something in `value` names: resolved props or a scene node, whose paints may
/// be images.
pub fn asset_ids(value: &Value) -> HashSet<&str> {
    let mut found = HashSet::new();
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            Value::Object(map) => {
                found.extend(map.get("assetId").and_then(Value::as_str));
                pending.extend(map.values());
            }
            Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    found
}

/// Every node that a pattern in `value` repeats: resolved props or a scene node.
pub fn repeated_ids(value: &Value) -> HashSet<&str> {
    let mut found = HashSet::new();
    crate::patterns::repeated(value, &mut |id| {
        found.insert(id);
    });
    found
}

/// Whether a scene root of these resolved props takes its content height at `width`
/// (`height:"hug"` under a row/column rule) instead of the viewport height.
pub fn root_hugs_height(props: &Value, width: f64) -> bool {
    let sizing = json!({"height":props["height"],"layout":props["layout"]});
    serde_json::from_value(sizing).is_ok_and(|props| fagent_layout::root_hugs_height(&props, width))
}

pub(crate) fn too_many_nodes() -> StorageError {
    invalid(&format!("Frame exceeds {MAX_FRAME_NODES} render nodes"))
}

fn invalid(message: &str) -> StorageError {
    StorageError::new("INVALID_REQUEST", message)
}
