//! Paint interaction overrides after layout/measurement, including inside stroke changes.
//! A variant never changes bounds, line wrapping, or descendant positions.
use fagent_layout::{Fill, Fills, Shadow, VectorStroke, VectorStrokePatch, MAX_TEXT_SHADOWS};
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
                    &node["props"]["cornerSmoothing"],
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
        let Some((overrides, hidden, smoothing)) = variants.get(node["id"].as_str().unwrap())
        else {
            continue;
        };
        // The box of a vector stays empty: its paint is in a field of its own.
        if let Some(vector) = node.get_mut("vector") {
            vector_paint(vector, overrides);
            if let Some(shadow) = overrides.get("shadow") {
                match shadow_layers(shadow, true) {
                    Some(layers) => {
                        set(
                            vector,
                            "shadow",
                            (!layers.is_empty()).then(|| json!(layers)),
                        );
                    }
                    None => invalid_shadow = true,
                }
            }
        }
        let painted = node.get("vector").is_some();
        let boxed = |key: &str| {
            matches!(
                key,
                "fill" | "stroke" | "shadow" | "radius" | "cornerSmoothing"
            )
        };
        let text = node["kind"] == "text";
        for (key, value) in overrides.iter().filter(|(key, _)| !(painted && boxed(key))) {
            if key == "fill" {
                // A state fill (one or a list) replaces every resting one, as a state stroke does.
                let Ok(fills) = Fills::deserialize(value) else {
                    continue;
                };
                let (fill, extra) = match fills.text().filter(|_| text) {
                    Some(own) => (own.clone(), Vec::new()),
                    None => fills.scene(),
                };
                node[key] = json!(fill);
                set(node, "extraFills", listed(&extra));
            } else if key == "blendMode" {
                // As in a layout: there is nothing behind the root.
                let shows = value != "normal" && !node["parentId"].is_null();
                set(node, key, shows.then(|| value.clone()));
            } else if key == "stroke" {
                // A state stroke (object or list) replaces every resting stroke, through the
                // layout's scene rules. Validation rejects a value that does not read.
                let Ok(stroke) = fagent_layout::StrokeProp::deserialize(value) else {
                    continue;
                };
                if text {
                    set(node, "textStroke", stroke.text_scene().map(|s| json!(s)));
                    continue;
                }
                let (first, extra) = stroke.scene();
                let fields = node.as_object_mut().unwrap();
                fields.remove("extraStrokes");
                match first {
                    Some(first) => {
                        fields.insert("stroke".into(), json!(first));
                        if !extra.is_empty() {
                            fields.insert("extraStrokes".into(), json!(extra));
                        }
                    }
                    None => {
                        fields.remove("stroke");
                    }
                }
            } else if key == "shadow" {
                // A state list replaces the resting list; `[]` clears it, like the scene omits it.
                match shadow_layers(value, text) {
                    Some(layers) => {
                        let field = if text { "textShadow" } else { "shadow" };
                        set(node, field, (!layers.is_empty()).then(|| json!(layers)));
                    }
                    // Validation should have caught it; never let a bad list erase the resting one.
                    None => invalid_shadow = true,
                }
            } else if key == "effects" {
                // As a shadow's. Validation rejects a value that does not read.
                let effects = Vec::<fagent_layout::Effect>::deserialize(value);
                let shown = effects.map(|effects| fagent_layout::shown_effects(&effects));
                match shown {
                    Ok(shown) if shown.is_empty() => {
                        node.as_object_mut().unwrap().remove(key);
                    }
                    Ok(shown) => node[key] = json!(shown),
                    Err(_) => {}
                }
            } else if key == "radius" && value.is_array() {
                node[key] = json!(sides(value));
            } else if key != "cornerSmoothing" {
                node[key] = value.clone();
            }
        }
        if !painted {
            corner_smoothing(node, overrides.get("cornerSmoothing").unwrap_or(smoothing));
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

/// A scene has `cornerSmoothing` only where it shows, which a state's radius may change too.
fn corner_smoothing(node: &mut Value, value: &Value) {
    let above_zero = |v: &Value| v.as_f64().is_some_and(|v| v > 0.0);
    let round = match &node["radius"] {
        Value::Array(radii) => radii.iter().any(above_zero),
        radius => above_zero(radius),
    };
    if round && above_zero(value) {
        node["cornerSmoothing"] = value.clone();
    } else {
        node.as_object_mut().unwrap().remove("cornerSmoothing");
    }
}

/// A state's `fill` replaces the one that parts without their own take. Its `stroke` changes the
/// resting one key by key, so that a color alone does not thin the icon; without a resting stroke
/// it is one of its own if it has a color, which may be a paint.
fn vector_paint(vector: &mut Value, overrides: &serde_json::Map<String, Value>) {
    if let Some(Ok(fills)) = overrides.get("fill").map(Fills::deserialize) {
        let (fill, extra) = fills.vector();
        vector["fill"] = json!(fill);
        set(vector, "extraFills", listed(&extra));
    }
    // A list would be read by position.
    let patch = overrides.get("stroke").filter(|stroke| stroke.is_object());
    let patch = patch.map(VectorStrokePatch::deserialize);
    if let Some(Ok(patch)) = patch {
        let resting = VectorStroke::deserialize(&vector["stroke"]).ok();
        if let Some(stroke) = patch.over(resting.as_ref()) {
            vector["stroke"] = json!(stroke);
        }
    }
}

/// What a scene has of a list of fills over the bottom one.
fn listed(extra: &[Fill]) -> Option<Value> {
    (!extra.is_empty()).then(|| json!(extra))
}

/// Reported once per scene when a state shadow cannot be painted; the resting shadow stays.
const STATE_SHADOW_INVALID: &str = "STATE_SHADOW_INVALID";

/// Normalized state layers (defaults filled in), or `None` when any layer is malformed or out
/// of the scene limits, or the list is longer than what a box accepts, or what has an `outline` of its
/// own: a text or a vector.
fn shadow_layers(value: &Value, outline: bool) -> Option<Vec<Shadow>> {
    let layers = Vec::<Shadow>::deserialize(value).ok()?;
    let valid = match outline {
        true => layers.len() <= MAX_TEXT_SHADOWS && layers.iter().all(Shadow::valid_on_outline),
        false => layers.len() <= 8 && layers.iter().all(Shadow::valid),
    };
    valid.then_some(layers)
}

/// Puts `value` into `field` of a scene node, or of its `vector`, which has none without a value.
fn set(node: &mut Value, field: &str, value: Option<Value>) {
    let fields = node.as_object_mut().unwrap();
    match value {
        Some(value) => fields.insert(field.into(), value),
        None => fields.remove(field),
    };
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
