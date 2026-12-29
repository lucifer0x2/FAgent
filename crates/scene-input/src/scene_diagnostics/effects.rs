//! Effects that a scene has and no renderer draws.
use super::undrawn::LISTED;
use fagent_layout::MAX_BACKDROPS;
use serde_json::{json, Value};

/// The effect types about what is behind a node.
const BACKDROPS: &[&str] = &["backdrop-blur"];

/// Adds an `EFFECT_LIMIT` diagnostic when the root frame has more backdrop effects than are drawn:
/// how many are left out, the first in scene order being drawn, and the first of those.
pub fn report_effects(scene: &mut Value) {
    let is_backdrop = |effect: &Value| {
        let kind = effect["type"].as_str();
        kind.is_some_and(|kind| BACKDROPS.contains(&kind))
    };
    let has = |n: &&Value| {
        let effects = n["effects"].as_array();
        n["hidden"] != true && effects.is_some_and(|effects| effects.iter().any(is_backdrop))
    };
    let nodes = scene["nodes"].as_array().into_iter().flatten();
    let beyond = nodes.filter(has).skip(MAX_BACKDROPS);
    let ids: Vec<Value> = beyond.map(|n| n["id"].clone()).collect();
    if ids.is_empty() {
        return;
    }
    let item = json!({"code":"EFFECT_LIMIT","limit":MAX_BACKDROPS,"count":ids.len(),
        "nodeIds":ids[..ids.len().min(LISTED)],
        "message":"A root frame draws this many backdrop effects; these boxes show their fills alone"});
    if let Some(diagnostics) = scene["diagnostics"].as_array_mut() {
        diagnostics.push(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backdrops_beyond_the_limit_are_named() {
        let node = |i: usize, kind: &str| json!({"id":format!("n{i}"),"effects":[{"type":kind,"radius":4}]});
        let scene = |n: usize, kind: &str| {
            let mut nodes: Vec<Value> = (0..n).map(|i| node(i, kind)).collect();
            nodes[0]["hidden"] = json!(true);
            let mut scene = json!({"nodes":nodes,"diagnostics":["KEPT"]});
            report_effects(&mut scene);
            scene["diagnostics"].clone()
        };
        // One is hidden.
        assert_eq!(scene(33, "backdrop-blur"), json!(["KEPT"]));
        assert_eq!(scene(80, "blur"), json!(["KEPT"]));
        let found = &scene(35, "backdrop-blur")[1];
        assert_eq!(
            (&found["code"], &found["count"]),
            (&json!("EFFECT_LIMIT"), &json!(2))
        );
        assert_eq!(found["nodeIds"], json!(["n33", "n34"]));
        assert_eq!(
            scene(80, "backdrop-blur")[1]["nodeIds"]
                .as_array()
                .unwrap()
                .len(),
            LISTED
        );
    }
}
