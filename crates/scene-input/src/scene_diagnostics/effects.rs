//! Effects and paints that a scene has and no renderer draws.
use super::undrawn::LISTED;
use crate::repeated_ids;
use fagent_layout::MAX_BACKDROPS;
use serde_json::{json, Value};
use std::collections::HashSet;

/// The effect types about what is behind a node.
const BACKDROPS: &[&str] = &["backdrop-blur", "glass"];

pub const EFFECT_LIMIT: &str = "EFFECT_LIMIT";
pub const PATTERN_EMPTY: &str = "PATTERN_EMPTY";

/// What [`backdrops`] and [`patterns`] find in a picture that shows those nodes of `scene` that `within`
/// says.
pub fn effects_not_shown(scene: &Value, within: &dyn Fn(&str) -> bool) -> Vec<Value> {
    let found = backdrops(scene, within).into_iter();
    found.chain(patterns(scene, within)).collect()
}

/// Adds those of the whole `scene`.
pub fn report_effects(scene: &mut Value) {
    let found = effects_not_shown(scene, &|_| true);
    if let Some(diagnostics) = scene["diagnostics"].as_array_mut() {
        diagnostics.extend(found);
    }
}

/// Whether `node` is seen in a picture of those that `within` says.
fn is_seen(node: &Value, within: &dyn Fn(&str) -> bool) -> bool {
    node["hidden"] != true && node["id"].as_str().is_some_and(within)
}

/// A [`PATTERN_EMPTY`] diagnostic for the nodes with a pattern whose node takes no space in this scene:
/// it is `visible:false`, or outside of a nested frame that is drawn alone.
fn patterns(scene: &Value, within: &dyn Fn(&str) -> bool) -> Option<Value> {
    let nodes = scene["nodes"].as_array().into_iter().flatten();
    let shown = nodes.filter(|n| n["hidden"] != true);
    let mut empty = Vec::new();
    // The nodes with a box, once some pattern asks for one.
    let mut boxes: Option<HashSet<&str>> = None;
    for node in shown.clone().filter(|n| is_seen(n, within)) {
        let repeated = repeated_ids(node);
        if repeated.is_empty() {
            continue;
        }
        let boxes = boxes.get_or_insert_with(|| {
            let side = |n: &Value, side: &str| n["bounds"][side].as_f64().unwrap_or_default();
            let has_box = |n: &&Value| side(n, "width") > 0.0 && side(n, "height") > 0.0;
            let with = shown.clone().filter(has_box);
            with.filter_map(|n| n["id"].as_str()).collect()
        });
        if !repeated.iter().all(|id| boxes.contains(id)) {
            empty.push(node["id"].clone());
        }
    }
    (!empty.is_empty()).then(|| {
        json!({"code":PATTERN_EMPTY,"count":empty.len(),"nodeIds":empty[..empty.len().min(LISTED)],
            "message":"The node that these patterns repeat takes no space here, so they paint nothing. To hide it alone, set its opacity to 0 and keep it visible"})
    })
}

/// An [`EFFECT_LIMIT`] diagnostic when the root frame has more backdrop effects than are drawn:
/// how many are left out, the first in scene order being drawn, and the first of those.
fn backdrops(scene: &Value, within: &dyn Fn(&str) -> bool) -> Option<Value> {
    let is_backdrop = |effect: &Value| {
        let kind = effect["type"].as_str();
        kind.is_some_and(|kind| BACKDROPS.contains(&kind))
    };
    // As `fagent_layout::backdrops_beyond_limit`: not what is faded out, nor what is in that.
    let mut faded = HashSet::new();
    let mut found = Vec::new();
    for n in scene["nodes"].as_array().into_iter().flatten() {
        let id = n["id"].as_str().unwrap_or_default();
        let around = n["parentId"].as_str().is_some_and(|id| faded.contains(id));
        if within(id) && (around || n["opacity"].as_f64().is_some_and(|own| own <= 0.0)) {
            faded.insert(id);
            continue;
        }
        let mut effects = n["effects"].as_array().into_iter().flatten();
        if is_seen(n, within) && effects.any(is_backdrop) {
            found.push(id);
        }
    }
    let ids = found.get(MAX_BACKDROPS..).unwrap_or_default();
    (!ids.is_empty()).then(|| {
        json!({"code":EFFECT_LIMIT,"limit":MAX_BACKDROPS,"count":ids.len(),
        "nodeIds":ids[..ids.len().min(LISTED)],
        "message":"A root frame draws this many backdrop effects; these boxes show their fills alone"})
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_without_a_tile_are_named() {
        let node = |id: &str, size: u32| {
            json!({"id":id,"bounds":{"x":0,"y":0,"width":size,"height":size},
            "extraFills":[{"type":"pattern","nodeId":"dots"}]})
        };
        let mut dots = node("dots", 4);
        dots["extraFills"] = json!([]);
        let mut scene = json!({"nodes":[node("a", 9), node("b", 9), dots],"diagnostics":[]});
        report_effects(&mut scene);
        assert_eq!(scene["diagnostics"], json!([]));
        // What is hidden shows nothing and lacks nothing.
        scene["nodes"][1]["hidden"] = json!(true);
        for change in [
            ("hidden", json!(true)),
            ("bounds", json!({"width":4,"height":0})),
        ] {
            let mut scene = scene.clone();
            scene["nodes"][2][change.0] = change.1;
            report_effects(&mut scene);
            let found = &scene["diagnostics"][0];
            assert_eq!(
                (&found["code"], &found["nodeIds"]),
                (&json!("PATTERN_EMPTY"), &json!(["a"]))
            );
        }
    }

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
        // One with `opacity` 0 does not count either, nor what is in it.
        let mut nodes: Vec<Value> = (0..34).map(|i| node(i, "glass")).collect();
        nodes[0]["opacity"] = json!(0.0);
        nodes[7]["parentId"] = json!("n0");
        let mut faded = json!({"nodes":nodes,"diagnostics":[]});
        report_effects(&mut faded);
        assert_eq!(faded["diagnostics"], json!([]));
        let found = &scene(35, "backdrop-blur")[1];
        assert_eq!(
            (&found["code"], &found["count"]),
            (&json!("EFFECT_LIMIT"), &json!(2))
        );
        assert_eq!(found["nodeIds"], json!(["n33", "n34"]));
        assert_eq!(scene(35, "glass")[1]["count"], json!(2));
        assert_eq!(
            scene(80, "backdrop-blur")[1]["nodeIds"]
                .as_array()
                .unwrap()
                .len(),
            LISTED
        );
    }
}
