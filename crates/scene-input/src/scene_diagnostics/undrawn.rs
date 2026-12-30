//! What a scene has and the Canvas2D painter does not draw. That painter is frozen
//! (`docs/REJECTED-APPROACHES.md`) and still used by the Chromium worker and the viewer's
//! `?renderer=canvas2d`; whatever only Vello draws gets a row here, so it is never left out in
//! silence.
use fagent_vector::{kurbo::Size, Corners};
use serde_json::{json, Value};

const CORNERS: &str = "cornerSmoothing";

/// Scene fields that painter does not know, with the authored property each comes from. A `/` goes
/// into an object or the entries of a list; the rows of a property stand together.
const CANVAS: &[(&str, &str)] = &[
    (CORNERS, CORNERS),
    // It draws any dash as a solid line.
    ("stroke/dashes", "stroke"),
    ("stroke/dashOffset", "stroke"),
    ("stroke/cap", "stroke"),
];

/// Whether `node` has what `field` names.
fn has(node: &Value, field: &str) -> bool {
    let mut found = vec![node];
    for key in field.split('/') {
        let lists = found.into_iter().flat_map(|v| match v {
            Value::Array(entries) => entries.as_slice(),
            one => std::slice::from_ref(one),
        });
        found = lists.filter_map(|v| v.get(key)).collect();
    }
    !found.is_empty()
}

/// Whether the smoothing of `node` shows: the corners of a pill or a disc have no room for any.
fn has_smooth_corners(node: &Value) -> bool {
    let number = |v: &Value| v.as_f64().unwrap_or_default();
    let (bounds, radius) = (&node["bounds"], &node["radius"]);
    let size = Size::new(number(&bounds["width"]), number(&bounds["height"]));
    let radii = std::array::from_fn(|i| number(radius.get(i).unwrap_or(radius)));
    Corners::new(size, radii, number(&node[CORNERS])).is_smooth()
}

/// Nodes named per property; the diagnostic counts them all.
const LISTED: usize = 20;

pub const CANVAS_NOT_DRAWN: &str = "CANVAS_NOT_DRAWN";

/// Each authored property that the Canvas2D painter leaves out of `scene`, with the IDs of the
/// nodes that have it, in paint order.
pub fn left_out_by_canvas(scene: &Value) -> impl Iterator<Item = (&'static str, Vec<&Value>)> {
    let mut properties: Vec<_> = CANVAS.iter().map(|(_, property)| *property).collect();
    properties.dedup();
    properties.into_iter().filter_map(|property| {
        let nodes = scene["nodes"].as_array().into_iter().flatten();
        let fields = || CANVAS.iter().filter(|(_, of)| *of == property);
        let left_out = |n: &Value| fields().any(|(field, _)| has(n, field));
        let ids = nodes.filter(|n| n["hidden"] != true);
        let ids = ids.filter(|n| left_out(n) && (property != CORNERS || has_smooth_corners(n)));
        let ids: Vec<&Value> = ids.map(|n| &n["id"]).collect();
        (!ids.is_empty()).then_some((property, ids))
    })
}

/// Adds a [`CANVAS_NOT_DRAWN`] diagnostic to `scene` for each such property: how many nodes have
/// it, and the first of them.
pub fn report_canvas(scene: &mut Value) {
    let found: Vec<Value> = left_out_by_canvas(scene)
        .map(|(property, ids)| {
            let first = &ids[..ids.len().min(LISTED)];
            json!({"code":CANVAS_NOT_DRAWN,"property":property,"count":ids.len(),"nodeIds":first})
        })
        .collect();
    if let Some(diagnostics) = scene["diagnostics"].as_array_mut() {
        diagnostics.extend(found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_canvas_leaves_out_is_named() {
        let plain = json!({"id":"a","fill":"#fff"});
        let mut scene = json!({"nodes":[plain],"diagnostics":["KEPT"]});
        report_canvas(&mut scene);
        assert_eq!(scene["diagnostics"], json!(["KEPT"]));

        let more = |id: &str| {
            json!({"id":id,"fill":"#fff","radius":8,"cornerSmoothing":0.6,
            "bounds":{"x":0,"y":0,"width":120,"height":48}})
        };
        let mut hidden = more("d");
        hidden["hidden"] = json!(true);
        // A pill is round however smooth its corners are said to be. This one is on one side alone.
        let mut pill = more("e");
        pill["radius"] = json!(999);
        let mut half = more("c");
        half["radius"] = json!([24, 8, 8, 24]);
        scene["nodes"] = json!([more("b"), half, hidden, pill]);
        report_canvas(&mut scene);
        let expected = json!({"code":"CANVAS_NOT_DRAWN","property":"cornerSmoothing","count":2,
            "nodeIds":["b","c"]});
        assert_eq!(scene["diagnostics"], json!(["KEPT", expected]));
    }

    /// One pair of lengths is what it has always drawn as a solid line without a word.
    #[test]
    fn a_dash_beyond_its_first_pair_is_named_on_boxes() {
        let quad = json!(["#000", "#000", "#000", "#000"]);
        let boxed = |id: &str, more: Value| {
            let mut stroke = json!({"color":quad,"dash":[4,2]});
            stroke
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            json!({"id":id,"kind":"frame","fill":"#fff","stroke":stroke})
        };
        let vector = json!({"stroke":{"dash":[4,2,1,2],"dashOffset":1}});
        let mut scene = json!({"diagnostics":[],"nodes":[
            boxed("a", json!({})),
            boxed("b", json!({"dashes":[4,2,1,2]})),
            boxed("c", json!({"cap":"round"})),
            boxed("d", json!({"dashOffset":3})),
            {"id":"v","kind":"vector","vector":vector},
        ]});
        report_canvas(&mut scene);
        let expected = json!({"code":"CANVAS_NOT_DRAWN","property":"stroke","count":3,
            "nodeIds":["b","c","d"]});
        assert_eq!(scene["diagnostics"], json!([expected]));
    }
}
