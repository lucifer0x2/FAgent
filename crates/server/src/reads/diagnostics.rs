use fagent_layout::Effect;
use fagent_storage::Node;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

/// Inspect the complete authored scope, before pagination or property filtering.
pub(super) fn for_scope(nodes: &[(&Node, usize)]) -> Value {
    let Some((frame, _)) = nodes.first() else {
        return json!([]);
    };
    if nodes.iter().any(|(node, depth)| {
        let layout = &node.props["layout"];
        stack(layout)
            || layout["breakpoints"]
                .as_array()
                .is_some_and(|entries| entries.iter().any(|entry| stack(&entry["layout"])))
            // Per-node breakpoint patches change bounds with the viewport.
            || (*depth > 0
                && node.props["responsive"]
                    .as_array()
                    .is_some_and(|entries| !entries.is_empty()))
            || (*depth > 0
                && ["width", "height"].into_iter().any(|key| {
                    node.props[key]
                        .as_str()
                        .is_some_and(|size| size == "fill" || size.ends_with('%'))
                }))
    }) {
        return json!([]);
    }
    let width = &frame.props["width"];
    let height = &frame.props["height"];
    json!([{
        "code": "NO_REFLOW_INFORMATION",
        "frameId": frame.id,
        "authoredSize": {"width": width, "height": height},
        "message": format!(
            "Frame '{}' has authored size {} × {}. All scoped nodes use free layout, explicitly or by default; this context contains no reflow information. State responsive assumptions or ask the user before treating an absolute-positioned implementation as complete.",
            frame.id, width, height
        )
    }])
}

/// Boxes named by one diagnostic.
const LISTED: usize = 20;

/// `EFFECT_HIDDEN` for the boxes of the scope whose own fill hides what an effect shows behind them.
/// `resolved` finds a node with literals in the place of its tokens and styles.
pub(super) fn hidden_effects<'a>(
    nodes: &[(&Node, usize)],
    resolved: impl Fn(&str) -> Option<&'a Node>,
) -> Option<Value> {
    let hides = |node: &Node| {
        let effects = node.props["effects"].as_array();
        let mut effects = effects.into_iter().flatten();
        effects.any(|effect| {
            let effect = Effect::deserialize(effect);
            effect.is_ok_and(|effect| effect.is_backdrop() && effect.shows())
        }) && is_opaque(&node.props["fill"])
    };
    let nodes = nodes.iter().filter_map(|(node, _)| resolved(&node.id));
    let ids: Vec<&str> = nodes
        .filter(|node| hides(node))
        .map(|node| node.id.as_str())
        .collect();
    (!ids.is_empty()).then(|| {
        json!({"code":"EFFECT_HIDDEN","count":ids.len(),"nodeIds":ids[..ids.len().min(LISTED)],
            "message":"The opaque fill of these boxes hides their backdrop effect. Give the fill some transparency, such as #ffffffb3."})
    })
}

/// `MASK_IN_LAYOUT` for the masks that a row or a column gives a place of their own, beside what is to be
/// seen through them.
pub(super) fn masks_in_layouts(nodes: &[(&Node, usize)]) -> Option<Value> {
    let is_mask = |node: &Node| match &node.props["isMask"] {
        Value::Bool(on) => *on,
        kind => kind.is_string(),
    };
    let mut masks = nodes
        .iter()
        .map(|(node, _)| *node)
        .filter(|n| is_mask(n))
        .peekable();
    masks.peek()?;
    let layouts: HashMap<&str, bool> = nodes
        .iter()
        .map(|(node, _)| (node.id.as_str(), stack(&node.props["layout"])))
        .collect();
    let in_layout = |node: &&Node| {
        let parent = node.parent_id.as_deref();
        node.props["visible"] != false && parent.is_some_and(|id| layouts.get(id) == Some(&true))
    };
    let ids: Vec<&str> = masks.filter(in_layout).map(|n| n.id.as_str()).collect();
    (!ids.is_empty()).then(|| {
        json!({"code":"MASK_IN_LAYOUT","count":ids.len(),"nodeIds":ids[..ids.len().min(LISTED)],
            "message":"A row or column places these masks beside what they mask. Put a mask and what it masks in a frame of layout mode free."})
    })
}

/// Whether nothing shows through a resolved `fill`, one or a list of which one is enough.
fn is_opaque(fill: &Value) -> bool {
    if let Some(list) = fill.as_array() {
        return list.iter().any(is_opaque);
    }
    let blends = |mode: &Value| !mode.is_null() && mode != "normal";
    if blends(&fill["blendMode"]) || fill["opacity"].as_f64().is_some_and(|v| v < 1.0) {
        return false;
    }
    let color = |color: &Value| {
        let hex = color.as_str().and_then(|color| color.strip_prefix('#'));
        hex.is_some_and(|hex| match hex.len() {
            4 => hex.ends_with(['f', 'F']),
            8 => hex[6..].eq_ignore_ascii_case("ff"),
            length => length == 3 || length == 6,
        })
    };
    match fill["stops"].as_array() {
        Some(stops) => !stops.is_empty() && stops.iter().all(|stop| color(&stop[1])),
        None if fill["type"] == "solid" => color(&fill["color"]),
        None => color(fill),
    }
}

fn stack(layout: &Value) -> bool {
    matches!(layout["mode"].as_str(), Some("row" | "column"))
}

/// Even a scope with responsive rules can produce identical bounds at the requested widths.
pub(super) fn unchanged(nodes: &[(&Node, usize)]) -> Value {
    let frame = nodes[0].0;
    let message = if nodes.iter().any(|(node, _)| stack(&node.props["layout"])) {
        "All descendant bounds are unchanged at the requested viewports. The scope contains stacks, but no reflow was observed for this comparison. State responsive assumptions or ask the user; this does not establish behavior at other sizes."
    } else {
        "All descendant bounds are unchanged at the requested viewports. Check other sizes or ask the user before inferring responsive behavior."
    };
    json!([{
        "code":"NO_REFLOW_INFORMATION", "frameId":frame.id, "reason":"UNCHANGED_BOUNDS",
        "authoredSize":{"width":frame.props["width"],"height":frame.props["height"]},
        "message":message
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mask_with_a_place_of_its_own_is_named() {
        let node = |id: &str, parent: &str, props: Value| -> Node {
            serde_json::from_value(json!({"id":id,"parentId":parent,"kind":"frame","sortKey":0,
                "props":props}))
            .unwrap()
        };
        let nodes = [
            node(
                "list",
                "page",
                json!({"layout":{"mode":"column"},"isMask":true}),
            ),
            node("a", "list", json!({"isMask":true})),
            node("b", "list", json!({"isMask":"luminance"})),
            node("off", "list", json!({"isMask":false})),
            node("hidden", "list", json!({"isMask":true,"visible":false})),
            node(
                "free",
                "list",
                json!({"layout":{"mode":"free"},"mask":"#000"}),
            ),
            node("c", "free", json!({"isMask":true})),
        ];
        let scope: Vec<(&Node, usize)> = nodes.iter().map(|n| (n, 1)).collect();
        let found = masks_in_layouts(&scope).unwrap();
        assert_eq!(
            (&found["code"], &found["count"]),
            (&json!("MASK_IN_LAYOUT"), &json!(2))
        );
        assert_eq!(found["nodeIds"], json!(["a", "b"]));
        assert!(masks_in_layouts(&scope[3..]).is_none());
    }

    #[test]
    fn a_backdrop_under_an_opaque_fill_is_named() {
        let node = |id: &str, fill: Value, kind: &str, radius: f64| -> Node {
            let effects = json!([{"type":kind,"radius":radius}]);
            serde_json::from_value(
                json!({"id":id,"parentId":"f","kind":"rectangle","sortKey":0,
                "props":{"fill":fill,"effects":effects}}),
            )
            .unwrap()
        };
        let fade = |end: &str| json!({"type":"linear","stops":[[0,"#fff"],[1,end]]});
        let faint = |opacity: f64, mode: &str| json!({"type":"solid","color":"#ffffff","opacity":opacity,"blendMode":mode});
        let nodes = [
            node("solid", json!("#ffffff"), "backdrop-blur", 8.0),
            node("full", json!("#FFFFFFFF"), "backdrop-blur", 8.0),
            node("fade", fade("#000"), "backdrop-blur", 8.0),
            node("glass", json!("#ffffffb3"), "backdrop-blur", 8.0),
            node("clear", fade("#0000"), "backdrop-blur", 8.0),
            node("none", Value::Null, "backdrop-blur", 8.0),
            node("layer", json!("#ffffff"), "blur", 8.0),
            node("off", json!("#ffffff"), "backdrop-blur", 0.0),
            node("pane", json!("#ffffff"), "glass", 0.0),
            node(
                "tinted",
                json!([faint(1.0, "screen")]),
                "backdrop-blur",
                8.0,
            ),
            node("faint", json!([faint(0.5, "normal")]), "backdrop-blur", 8.0),
            node(
                "list",
                json!(["#fff", faint(1.0, "screen")]),
                "backdrop-blur",
                8.0,
            ),
        ];
        let scope: Vec<(&Node, usize)> = nodes.iter().map(|n| (n, 1)).collect();
        let find = |id: &str| nodes.iter().find(|n| n.id == id);
        let found = hidden_effects(&scope, find).unwrap();
        assert_eq!(found["code"], "EFFECT_HIDDEN");
        assert_eq!(
            found["nodeIds"],
            json!(["solid", "full", "fade", "pane", "list"])
        );
        assert!(hidden_effects(&scope[3..8], find).is_none());
        assert!(hidden_effects(&scope[9..11], find).is_none());
    }
}
