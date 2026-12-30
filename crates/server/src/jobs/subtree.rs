//! Cuts one node's subtree out of a computed frame scene, as a scene of its own: the node at the
//! origin, its viewport equal to its layout bounds, and no ancestors, so ancestor clip and
//! opacity do not apply. Text line positions are node-relative and need no shift. The nodes that its patterns
//! repeat come along from wherever they are, as roots that are not drawn themselves. The picture is of the node as
//! it is laid out, upright and once, in its box: whoever puts it into a page turns and repeats it there.
use crate::error::{ApiError, Result};
use fagent_scene_input::repeated_ids;
use serde_json::{json, Value};
use std::collections::HashSet;

pub fn scene(frame: &Value, node_id: &str) -> Result<Value> {
    let nodes = frame["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let root = nodes.iter().find(|n| n["id"] == node_id).ok_or_else(|| {
        ApiError::new("NODE_NOT_FOUND", "Node is not in the computed frame scene")
    })?;
    let bounds = &root["bounds"];
    let (x, y) = (bounds["x"].as_f64(), bounds["y"].as_f64());
    let (width, height) = (bounds["width"].as_f64(), bounds["height"].as_f64());
    let (Some(x), Some(y), Some(width), Some(height)) = (x, y, width, height) else {
        return Err(ApiError::new("WORKER_FAILED", "Scene node has no bounds"));
    };
    if root["hidden"] == true {
        return Err(ApiError::new(
            "EMPTY_BOUNDS",
            "Node is hidden (visible:false) and takes no layout space",
        ));
    }
    if width <= 0.0 || height <= 0.0 {
        return Err(ApiError::new(
            "EMPTY_BOUNDS",
            "Node has zero width or height in its frame's layout",
        ));
    }
    let own = below(nodes, HashSet::from([node_id.to_owned()]));
    let mut kept = own.clone();
    loop {
        let inside = nodes.iter().filter(|n| kept.contains(id_of(n)));
        let more = inside.flat_map(repeated_ids).map(str::to_owned);
        let more: HashSet<String> = more.collect();
        if more.is_subset(&kept) {
            break;
        }
        kept = below(nodes, kept.union(&more).cloned().collect());
    }
    // The node first: it is the one that is exported.
    let (first, others) = (nodes.iter()).partition::<Vec<_>, _>(|n| own.contains(id_of(n)));
    let mut out = Vec::new();
    for node in first.into_iter().chain(others) {
        let id = id_of(node);
        if !kept.contains(id) {
            continue;
        }
        let parent = node["parentId"].as_str();
        let mut node = node.clone();
        if id == node_id {
            node["parentId"] = Value::Null;
            for key in ["rotate", "flip", "repeat"] {
                node.as_object_mut().map(|node| node.remove(key));
            }
        } else if !parent.is_some_and(|parent| kept.contains(parent)) {
            node["parentId"] = Value::Null;
            node["opacity"] = json!(0);
        }
        let b = &mut node["bounds"];
        b["x"] = json!(b["x"].as_f64().unwrap_or_default() - x);
        b["y"] = json!(b["y"].as_f64().unwrap_or_default() - y);
        out.push(node);
    }
    let mut scene = frame.clone();
    scene["nodes"] = Value::Array(out);
    scene["provenance"]["viewport"] = json!({"width":width,"height":height});
    Ok(scene)
}

fn id_of(node: &Value) -> &str {
    node["id"].as_str().unwrap_or_default()
}

/// The nodes of `ids` and everything in them. Scene nodes are in paint order, parents before children.
fn below(nodes: &[Value], mut ids: HashSet<String>) -> HashSet<String> {
    for node in nodes {
        let parent = node["parentId"].as_str();
        if parent.is_some_and(|parent| ids.contains(parent)) {
            ids.insert(id_of(node).to_owned());
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::scene;
    use serde_json::json;

    fn node(id: &str, parent: Option<&str>, x: f64, y: f64, w: f64, h: f64) -> serde_json::Value {
        json!({"id":id,"parentId":parent,"bounds":{"x":x,"y":y,"width":w,"height":h},"lines":[]})
    }

    #[test]
    fn keeps_descendants_shifted_to_the_node_origin() {
        let frame = json!({"provenance":{"viewport":{"width":400,"height":300}},"nodes":[
            node("frame", None, 0.0, 0.0, 400.0, 300.0),
            node("card", Some("frame"), 20.0, 30.0, 133.5, 64.0),
            node("icon", Some("card"), 28.0, 40.0, 16.0, 16.0),
            node("other", Some("frame"), 200.0, 30.0, 50.0, 50.0),
        ]});
        let sub = scene(&frame, "card").unwrap();
        let ids: Vec<_> = sub["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].clone())
            .collect();
        assert_eq!(ids, [json!("card"), json!("icon")]);
        assert_eq!(sub["nodes"][0]["parentId"], json!(null));
        assert_eq!(sub["nodes"][0]["bounds"]["x"], json!(0.0));
        assert_eq!(sub["nodes"][1]["bounds"]["x"], json!(8.0));
        assert_eq!(sub["nodes"][1]["bounds"]["y"], json!(10.0));
        assert_eq!(
            sub["provenance"]["viewport"],
            json!({"width":133.5,"height":64.0})
        );
    }

    #[test]
    fn a_node_by_itself_is_upright_and_once() {
        let mut nodes = vec![
            node("card", None, 0.0, 0.0, 40.0, 30.0),
            node("icon", Some("card"), 8.0, 4.0, 16.0, 16.0),
        ];
        let turn = json!({"rotate":30,"flip":"x","repeat":{"type":"radial","count":4}});
        for node in &mut nodes {
            let turn = turn.as_object().unwrap().clone();
            node.as_object_mut().unwrap().extend(turn);
        }
        let sub = scene(&json!({"provenance":{},"nodes":nodes}), "card").unwrap();
        for (i, there) in [false, true].into_iter().enumerate() {
            let keys = ["rotate", "flip", "repeat"];
            let has = |key: &str| sub["nodes"][i].get(key).is_some();
            assert_eq!(keys.map(has), [there; 3]);
        }
    }

    #[test]
    fn what_a_pattern_repeats_comes_along() {
        let mut nodes = vec![
            node("frame", None, 0.0, 0.0, 400.0, 300.0),
            node("tiles", Some("frame"), 300.0, 0.0, 20.0, 20.0),
            node("dot", Some("tiles"), 304.0, 4.0, 8.0, 8.0),
            node("card", Some("frame"), 20.0, 30.0, 100.0, 64.0),
            node("inner", Some("card"), 30.0, 40.0, 10.0, 10.0),
            node("far", Some("frame"), 350.0, 0.0, 5.0, 5.0),
        ];
        let pattern = |id: &str| json!([{"type":"pattern","nodeId":id}]);
        nodes[4]["extraFills"] = pattern("tiles");
        // And what those repeat.
        nodes[2]["stroke"] = json!({"paint":pattern("far")[0]});
        let frame = json!({"provenance":{},"nodes":nodes});
        let sub = scene(&frame, "card").unwrap();
        let kept: Vec<_> = (sub["nodes"].as_array().unwrap().iter())
            .map(|n| (&n["id"], &n["parentId"], &n["opacity"], &n["bounds"]["x"]))
            .collect();
        assert_eq!(
            json!(kept),
            json!([
                ["card", null, null, 0.0],
                ["inner", "card", null, 10.0],
                ["tiles", null, 0, 280.0],
                ["dot", "tiles", null, 284.0],
                ["far", null, 0, 330.0]
            ])
        );
    }

    #[test]
    fn zero_size_node_is_empty_bounds() {
        let frame = json!({"provenance":{},"nodes":[node("line", None, 0.0, 0.0, 0.0, 20.0)]});
        assert_eq!(scene(&frame, "line").unwrap_err().0.code, "EMPTY_BOUNDS");
    }

    #[test]
    fn hidden_node_is_empty_bounds_with_its_own_message() {
        let mut ghost = node("ghost", None, 0.0, 0.0, 0.0, 0.0);
        ghost["hidden"] = json!(true);
        let frame = json!({"provenance":{},"nodes":[ghost]});
        let error = scene(&frame, "ghost").unwrap_err().0;
        assert_eq!(error.code, "EMPTY_BOUNDS");
        assert!(error.message.contains("visible:false"), "{}", error.message);
    }
}
