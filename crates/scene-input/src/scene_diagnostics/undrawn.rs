//! What a scene has and the Canvas2D painter does not draw. That painter is frozen
//! (`docs/REJECTED-APPROACHES.md`) and still used by the Chromium worker and the viewer's
//! `?renderer=canvas2d`; whatever only Vello draws gets a row here, so it is never left out in
//! silence.
use serde_json::{json, Value};

/// Scene fields that painter does not know, with the authored property each comes from. A `/` goes
/// into an object or the entries of a list; the rows of a property stand together.
const CANVAS: &[(&str, &str)] = &[
    ("fontFeatures", "fontFeatures"),
    ("fontVariations", "fontVariations"),
    // It draws a solid line in the color of the text, without gaps.
    ("decoration/style", "textDecoration"),
    ("decoration/color", "textDecoration"),
    ("lines/gaps", "textDecoration"),
    // It draws the line straight.
    ("textPath", "textPath"),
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
        let ids = ids.filter(|n| left_out(n));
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

        let more = |id: &str| json!({"id":id,"fill":"#fff","fontFeatures":{"tnum":1}});
        let mut hidden = more("d");
        hidden["hidden"] = json!(true);
        scene["nodes"] = json!([more("b"), more("c"), hidden]);
        report_canvas(&mut scene);
        let expected = json!({"code":"CANVAS_NOT_DRAWN","property":"fontFeatures","count":2,
            "nodeIds":["b","c"]});
        assert_eq!(scene["diagnostics"], json!(["KEPT", expected]));
    }

    #[test]
    fn how_a_text_is_set_is_named() {
        let text = |id: &str, look: Value| {
            let mut n = json!({"id":id,"kind":"text","fill":"#fff","lines":[{"text":"a"}],
                "decoration":{"line":"underline","offset":1,"thickness":1}});
            let look = look.as_object().unwrap().clone();
            n.as_object_mut().unwrap().extend(look);
            n
        };
        let mut scene = json!({"diagnostics":[],"nodes":[
            text("plain", json!({})),
            text("a", json!({"fontFeatures":{"tnum":1},"fontVariations":{"wdth":85}})),
            text("b", json!({"decoration":{"line":"underline","style":"wavy","color":"#f00"}})),
            text("c", json!({"lines":[{"text":"a"},{"text":"g","gaps":[[0,4]]}]})),
            text("d", json!({"textPath":{"path":"M0 9h9"}})),
        ]});
        report_canvas(&mut scene);
        let found = scene["diagnostics"].as_array().unwrap();
        let found: Vec<_> = found
            .iter()
            .map(|d| (&d["property"], &d["nodeIds"]))
            .collect();
        assert_eq!(
            json!(found),
            json!([
                ["fontFeatures", ["a"]],
                ["fontVariations", ["a"]],
                ["textDecoration", ["b", "c"]],
                ["textPath", ["d"]]
            ])
        );
    }
}
