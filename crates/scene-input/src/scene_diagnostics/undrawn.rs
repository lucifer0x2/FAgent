//! What a scene has and the Canvas2D painter does not draw. That painter is frozen
//! (`docs/REJECTED-APPROACHES.md`) and still used by the Chromium worker and the viewer's
//! `?renderer=canvas2d`; whatever only Vello draws gets a row here, so it is never left out in
//! silence.
use serde_json::{json, Value};

/// Scene fields that painter does not know, with the authored property each comes from.
const CANVAS: &[(&str, &str)] = &[
    ("extraFills", "fill"),
    ("cornerSmoothing", "cornerSmoothing"),
    ("effects", "effects"),
];

/// Nodes named per property; the diagnostic counts them all.
pub(super) const LISTED: usize = 20;

pub const CANVAS_NOT_DRAWN: &str = "CANVAS_NOT_DRAWN";

/// Each authored property that the Canvas2D painter leaves out of `scene`, with the IDs of the
/// nodes that have it, in paint order.
pub fn left_out_by_canvas(scene: &Value) -> impl Iterator<Item = (&'static str, Vec<&Value>)> {
    CANVAS.iter().filter_map(|(field, property)| {
        let nodes = scene["nodes"].as_array().into_iter().flatten();
        // Of a vector it draws nothing at all, which has a code of its own.
        let ids = nodes.filter(|n| n["hidden"] != true && n["kind"] != "vector");
        let ids = ids.filter(|n| n.get(field).is_some());
        let ids: Vec<&Value> = ids.map(|n| &n["id"]).collect();
        (!ids.is_empty()).then_some((*property, ids))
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
        let mut scene = json!({"nodes":[plain.clone()],"diagnostics":["KEPT"]});
        report_canvas(&mut scene);
        assert_eq!(scene["diagnostics"], json!(["KEPT"]));

        let more = |id: &str| json!({"id":id,"fill":"#fff","extraFills":["#0003"]});
        let mut hidden = more("d");
        hidden["hidden"] = json!(true);
        scene["nodes"] = json!([more("b"), more("c"), hidden]);
        report_canvas(&mut scene);
        let expected =
            json!({"code":"CANVAS_NOT_DRAWN","property":"fill","count":2,"nodeIds":["b","c"]});
        assert_eq!(scene["diagnostics"], json!(["KEPT", expected]));

        let smooth = json!({"id":"e","fill":"#fff","radius":8,"cornerSmoothing":0.6});
        let mut scene = json!({"nodes":[plain, smooth],"diagnostics":[]});
        report_canvas(&mut scene);
        let expected = json!({"code":"CANVAS_NOT_DRAWN","property":"cornerSmoothing","count":1,
            "nodeIds":["e"]});
        assert_eq!(scene["diagnostics"], json!([expected]));

        let effects = json!([{"type":"blur","radius":4}]);
        scene["nodes"] = json!([{"id":"e","effects":effects},
            {"id":"v","kind":"vector","effects":effects}]);
        scene["diagnostics"] = json!([]);
        report_canvas(&mut scene);
        let expected =
            json!({"code":"CANVAS_NOT_DRAWN","property":"effects","count":1,"nodeIds":["e"]});
        assert_eq!(scene["diagnostics"], json!([expected]));
    }
}
