//! What an SVG file leaves out of a scene or only comes near to, one row each, so that nothing is
//! left out in silence. `fagent_scene_input::scene_diagnostics` has the same for Canvas2D.
use serde_json::Value;

/// A diagnostic code of an SVG file, and whether a scene node has what it is about.
type Omission = (&'static str, fn(&Value) -> bool);

const SVG: &[Omission] = &[
    ("SVG_STROKE_NOT_EXPORTED", |n| !n["stroke"].is_null()),
    ("SVG_SHADOW_NOT_EXPORTED", |n| {
        has_items(&n["shadow"]) || has_items(&n["textShadow"])
    }),
    // A turn in steps: SVG has no conic gradient.
    ("SVG_PAINT_APPROXIMATED", |n| {
        paints(n).any(|paint| paint["type"] == "conic")
    }),
    ("SVG_EFFECT_NOT_EXPORTED", |n| {
        let mut effects = n["effects"].as_array().into_iter().flatten();
        effects.any(|effect| {
            let is_even = !effect["radius"].is_array();
            !(effect["type"] == "texture" || effect["type"] == "blur" && is_even)
        })
    }),
];

/// Those an SVG file has, which leaves out the stroke of a box.
fn paints(node: &Value) -> impl Iterator<Item = &Value> {
    let extra = [&node["extraFills"], &node["vector"]["extraFills"]];
    let extra = extra.into_iter().filter_map(Value::as_array).flatten();
    let own = [
        &node["fill"],
        &node["vector"]["fill"],
        &node["vector"]["stroke"]["color"],
        &node["textStroke"]["paint"],
        &node["mask"],
    ];
    own.into_iter().chain(extra)
}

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
        let filled = |kind: &str| json!({"nodes":[{"extraFills":["#fff",{"type":kind}]}]});
        assert_eq!(by_svg(&filled("diamond")).count(), 0);
        assert!(by_svg(&filled("conic")).eq(["SVG_PAINT_APPROXIMATED"]));
        let icon = json!({"nodes":[{"fill":"transparent","vector":{"fill":{"type":"conic"}}}]});
        assert!(by_svg(&icon).eq(["SVG_PAINT_APPROXIMATED"]));
        let more = json!({"fill":"#fff","extraFills":[{"type":"conic","blendMode":"multiply"}]});
        let icon = json!({"nodes":[{"fill":"transparent","vector":more}]});
        assert!(by_svg(&icon).eq(["SVG_PAINT_APPROXIMATED"]));
        // Its stroke is drawn as its fill is, and its shadow by a filter.
        let vector = json!({"stroke":{"color":{"type":"conic"}},"shadow":[{"y":4}]});
        let icon = json!({"nodes":[{"fill":"transparent","vector":vector}]});
        assert!(by_svg(&icon).eq(["SVG_PAINT_APPROXIMATED"]));
        let effects = |kind: &str, radius: Value| {
            let scene = json!({"nodes":[{"effects":[{"type":kind,"radius":radius}]}]});
            by_svg(&scene).count()
        };
        let four = |kind: &str| effects(kind, json!(4));
        assert_eq!((four("blur"), four("backdrop-blur")), (0, 1));
        assert_eq!((four("texture"), four("dither"), four("glass")), (0, 1, 1));
        assert_eq!(effects("blur", json!([0, 4])), 1, "it grows");
        // The outline of a text is drawn, its shadow is not.
        let text = |kind: &str| json!({"nodes":[{"textStroke":{"paint":{"type":kind}}}]});
        assert_eq!(by_svg(&text("linear")).count(), 0);
        assert!(by_svg(&text("conic")).eq(["SVG_PAINT_APPROXIMATED"]));
        let shadow = json!({"nodes":[{"textShadow":[{"y":4}]}]});
        assert!(by_svg(&shadow).eq(["SVG_SHADOW_NOT_EXPORTED"]));
    }
}
