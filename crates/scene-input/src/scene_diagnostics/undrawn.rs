//! What a scene has and the Canvas2D painter does not draw. That painter is frozen
//! (`docs/REJECTED-APPROACHES.md`) and still used by the Chromium worker and the viewer's
//! `?renderer=canvas2d`; whatever only Vello draws gets a row here, so it is never left out in
//! silence.
use serde_json::{json, Value};

/// Scene fields that painter does not know, with the authored property each comes from.
const CANVAS: &[(&str, &str)] = &[("extraFills", "fill")];

/// Nodes named per property; the diagnostic counts them all.
const LISTED: usize = 20;

/// Adds a `CANVAS_NOT_DRAWN` diagnostic for each authored property that the Canvas2D painter
/// leaves out of `scene`: how many nodes have it, and the first of them.
pub fn report_canvas(scene: &mut Value) {
    let mut found = Vec::new();
    for (field, property) in CANVAS {
        let nodes = scene["nodes"].as_array().into_iter().flatten();
        let ids = nodes.filter(|n| n["hidden"] != true && n.get(field).is_some());
        let ids: Vec<&Value> = ids.map(|n| &n["id"]).collect();
        if !ids.is_empty() {
            let first = &ids[..ids.len().min(LISTED)];
            found.push(json!({"code":"CANVAS_NOT_DRAWN","property":property,
                "count":ids.len(),"nodeIds":first}));
        }
    }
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

        let more = |id: &str| json!({"id":id,"fill":"#fff","extraFills":["#0003"]});
        let mut hidden = more("d");
        hidden["hidden"] = json!(true);
        scene["nodes"] = json!([more("b"), more("c"), hidden]);
        report_canvas(&mut scene);
        let expected =
            json!({"code":"CANVAS_NOT_DRAWN","property":"fill","count":2,"nodeIds":["b","c"]});
        assert_eq!(scene["diagnostics"], json!(["KEPT", expected]));
    }
}
