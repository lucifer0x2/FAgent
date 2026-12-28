//! What an SVG file leaves out of a scene, one row per property, so that nothing is left out in
//! silence. `fagent_scene_input::scene_diagnostics` has the same for Canvas2D.
use serde_json::Value;

/// A diagnostic code of an SVG file, and whether a scene node has what it is about.
type Omission = (&'static str, fn(&Value) -> bool);

const SVG: &[Omission] = &[
    ("SVG_STROKE_NOT_EXPORTED", |n| !n["stroke"].is_null()),
    ("SVG_SHADOW_NOT_EXPORTED", |n| has_items(&n["shadow"])),
];

fn has_items(value: &Value) -> bool {
    value.as_array().is_some_and(|items| !items.is_empty())
}

fn nodes(scene: &Value) -> impl Iterator<Item = &Value> {
    scene["nodes"].as_array().into_iter().flatten()
}

/// The codes for what an SVG file of `scene` leaves out.
pub(super) fn by_svg(scene: &Value) -> impl Iterator<Item = &'static str> + '_ {
    let found = SVG.iter().filter(|(_, has)| nodes(scene).any(has));
    found.map(|(code, _)| *code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn svg_codes_come_once_and_in_order() {
        let node = json!({"stroke":{"width":[1,1,1,1]},"shadow":[{"y":4}]});
        let scene = json!({"nodes":[{"shadow":[]},node.clone(),node]});
        let codes: Vec<_> = by_svg(&scene).collect();
        assert_eq!(
            codes,
            ["SVG_STROKE_NOT_EXPORTED", "SVG_SHADOW_NOT_EXPORTED"]
        );
    }
}
