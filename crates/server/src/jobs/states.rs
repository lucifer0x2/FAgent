//! Paint interaction overrides after layout/measurement, including inside stroke changes.
//! A variant never changes bounds, line wrapping, or descendant positions.
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

pub(super) fn apply(scene: &mut Value, input: &Value) {
    let state = input["state"].as_str().unwrap_or("default");
    if state == "default" {
        return;
    }
    let variants: HashMap<_, _> = input["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|node| {
            Some((
                node["id"].as_str()?,
                (
                    node["props"]["states"][state].as_object()?,
                    node["props"]["visible"] == false,
                ),
            ))
        })
        .collect();
    if variants.is_empty() {
        scene["diagnostics"]
            .as_array_mut()
            .unwrap()
            .push(json!("STATE_NOT_DECLARED"));
    }
    let mut invalid_shadow = false;
    for node in scene["nodes"].as_array_mut().unwrap() {
        let Some((overrides, hidden)) = variants.get(node["id"].as_str().unwrap()) else {
            continue;
        };
        for (key, value) in *overrides {
            if key == "stroke" {
                // A state stroke (object or list) replaces every resting stroke.
                let fields = node.as_object_mut().unwrap();
                fields.remove("extraStrokes");
                let entries = value
                    .as_array()
                    .map_or(std::slice::from_ref(value), Vec::as_slice);
                let mut painted = entries.iter().filter_map(scene_stroke);
                match painted.next() {
                    Some(first) => {
                        fields.insert("stroke".into(), first);
                        let extra: Vec<Value> = painted.collect();
                        if !extra.is_empty() {
                            fields.insert("extraStrokes".into(), Value::Array(extra));
                        }
                    }
                    None => {
                        fields.remove("stroke");
                    }
                }
            } else if key == "shadow" {
                // A state list replaces the resting list; `[]` clears it, like the scene omits it.
                match shadow_layers(value) {
                    Some(layers) if layers.is_empty() => {
                        node.as_object_mut().unwrap().remove(key);
                    }
                    Some(layers) => node[key] = json!(layers),
                    // Validation should have caught it; never let a bad list erase the resting one.
                    None => invalid_shadow = true,
                }
            } else if key == "radius" && value.is_array() {
                node[key] = json!(sides(value));
            } else if key == "fill" && value.is_object() {
                // Reuse the layout paint defaults and normalization for interaction variants.
                let mut paint = value.clone();
                let props = paint.as_object_mut().unwrap();
                if value["type"] == "linear" {
                    props.entry("angle").or_insert(json!(180));
                }
                if value["type"] == "radial" {
                    props.entry("center").or_insert(json!([0.5, 0.5]));
                    props.entry("radius").or_insert(Value::Null);
                }
                node[key] = paint;
            } else {
                node[key] = value.clone();
            }
        }
        // Expansion encodes visible:false as opacity zero; a variant must not unhide it.
        if *hidden {
            node["opacity"] = json!(0);
        }
    }
    if invalid_shadow {
        scene["diagnostics"]
            .as_array_mut()
            .unwrap()
            .push(json!(STATE_SHADOW_INVALID));
    }
}

/// Reported once per scene when a state shadow cannot be painted; the resting shadow stays.
const STATE_SHADOW_INVALID: &str = "STATE_SHADOW_INVALID";

/// Normalized state layers (defaults filled in), or `None` when any layer is malformed or out
/// of the scene limits, or the list is longer than the 8 layers a box accepts.
fn shadow_layers(value: &Value) -> Option<Vec<fagent_layout::Shadow>> {
    let layers = Vec::<fagent_layout::Shadow>::deserialize(value).ok()?;
    (layers.len() <= 8 && layers.iter().all(fagent_layout::Shadow::valid)).then_some(layers)
}

/// The scene form of one state stroke, or `None` when every side is 0 wide.
fn scene_stroke(value: &Value) -> Option<Value> {
    let width = sides(value.get("width").unwrap_or(&json!(1)));
    if width.iter().all(|v| v.as_f64() == Some(0.)) {
        return None;
    }
    let mut stroke = json!({"color":sides(&value["color"]),"width":width,
        "align":value["align"].as_str().unwrap_or("inside")});
    // `dash: []` (or `null`) is solid: the scene carries no dash.
    let dashed = |d: &&Value| d.as_array().is_some_and(|d| !d.is_empty());
    if let Some(dash) = value.get("dash").filter(dashed) {
        stroke["dash"] = dash.clone();
    }
    Some(stroke)
}

fn sides(value: &Value) -> Vec<Value> {
    match value.as_array().map(Vec::as_slice) {
        Some([a]) => vec![a.clone(); 4],
        Some([a, b]) => vec![a.clone(), b.clone(), a.clone(), b.clone()],
        Some([a, b, c]) => vec![a.clone(), b.clone(), c.clone(), b.clone()],
        Some(v) => v.to_vec(),
        None => vec![value.clone(); 4],
    }
}

#[cfg(test)]
#[path = "states_tests.rs"]
mod tests;
