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
    ("extraFills", "fill"),
    (CORNERS, CORNERS),
    ("effects", "effects"),
    // It draws the mean color.
    ("stroke/paint", "stroke"),
    // It draws any dash as a solid line.
    ("stroke/dashes", "stroke"),
    ("stroke/dashOffset", "stroke"),
    ("stroke/cap", "stroke"),
    ("textStroke", "stroke"),
    ("textShadow", "shadow"),
    // It draws them like any other.
    ("shadow/blendMode", "shadow"),
    ("shadow/showBehind", "shadow"),
    ("fontFeatures", "fontFeatures"),
    ("fontVariations", "fontVariations"),
    // It draws a solid line in the color of the text, without gaps.
    ("decoration/style", "textDecoration"),
    ("decoration/color", "textDecoration"),
    ("lines/gaps", "textDecoration"),
    // It draws the line straight.
    ("textPath", "textPath"),
    ("blendMode", "blendMode"),
    // One of a paint is in `extraFills`.
    ("adjust", "adjust"),
    ("mask", "mask"),
    // It draws the mask like any other node, and all of what that masks.
    ("isMask", "isMask"),
    // It draws the node upright, and once.
    ("rotate", "rotate"),
    ("flip", "flip"),
    ("repeat", "repeat"),
];

/// Whether `node` has what `field` names. A gradient is no news to that painter, but it fills boxes
/// only: such a text it leaves out.
fn has(node: &Value, field: &str) -> bool {
    let gradient_text =
        || field == "extraFills" && node["kind"] == "text" && node["fill"].is_object();
    let mut found = vec![node];
    for key in field.split('/') {
        let lists = found.into_iter().flat_map(|v| match v {
            Value::Array(entries) => entries.as_slice(),
            one => std::slice::from_ref(one),
        });
        found = lists.filter_map(|v| v.get(key)).collect();
    }
    !found.is_empty() || gradient_text()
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
pub(super) const LISTED: usize = 20;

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
        // Of a vector it draws nothing at all, which has a code of its own. What that masks it draws.
        let drawn = |n: &&Value| n["kind"] != "vector" || property == "isMask";
        let ids = nodes.filter(|n| n["hidden"] != true).filter(drawn);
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

        let effects = json!([{"type":"blur","radius":4}]);
        scene["nodes"] = json!([{"id":"e","effects":effects},
            {"id":"v","kind":"vector","effects":effects}]);
        scene["diagnostics"] = json!([]);
        report_canvas(&mut scene);
        let expected =
            json!({"code":"CANVAS_NOT_DRAWN","property":"effects","count":1,"nodeIds":["e"]});
        assert_eq!(scene["diagnostics"], json!([expected]));
    }

    /// A pill is round however smooth its corners are said to be.
    #[test]
    fn smoothed_corners_are_named_where_they_show() {
        let smooth = |id: &str, radius: Value| {
            json!({"id":id,"fill":"#fff","radius":radius,"cornerSmoothing":0.6,
            "bounds":{"x":0,"y":0,"width":120,"height":48}})
        };
        let mut hidden = smooth("hidden", json!(8));
        hidden["hidden"] = json!(true);
        let half = smooth("half", json!([24, 8, 8, 24]));
        let mut scene = json!({"diagnostics":[],
            "nodes":[smooth("all", json!(8)), half, hidden, smooth("pill", json!(999))]});
        report_canvas(&mut scene);
        let expected = json!({"code":"CANVAS_NOT_DRAWN","property":"cornerSmoothing","count":2,
            "nodeIds":["all","half"]});
        assert_eq!(scene["diagnostics"], json!([expected]));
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
        let vector = json!({"stroke":{"dash":[4,2,1,2],"dashOffset":1},"shadow":[{}]});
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

    #[test]
    fn blend_modes_and_the_options_of_shadows_are_named() {
        let mut scene = json!({"diagnostics":[],"nodes":[
            {"id":"a","blendMode":"multiply"},
            {"id":"b","shadow":[{"y":1}]},
            {"id":"c","shadow":[{"y":1},{"y":2,"blendMode":"screen"}]},
            {"id":"d","shadow":[{"y":2,"showBehind":true}],"blendMode":"hue"},
            {"id":"e","kind":"vector","blendMode":"hue"},
        ]});
        report_canvas(&mut scene);
        let found = scene["diagnostics"].as_array().unwrap().iter();
        let found: Vec<_> = found.map(|d| (&d["property"], &d["nodeIds"])).collect();
        assert_eq!(
            json!(found),
            json!([["shadow", ["c", "d"]], ["blendMode", ["a", "d"]]])
        );
    }

    #[test]
    fn masks_are_named_and_a_vector_that_masks_as_well() {
        let mut scene = json!({"diagnostics":[],"nodes":[
            {"id":"a","mask":{"type":"linear"}},
            {"id":"b","isMask":"alpha"},
            {"id":"c","kind":"vector","mask":"#000","isMask":"luminance"},
            {"id":"d","isMask":"alpha","hidden":true},
        ]});
        report_canvas(&mut scene);
        let found = scene["diagnostics"].as_array().unwrap().iter();
        let found: Vec<_> = found.map(|d| (&d["property"], &d["nodeIds"])).collect();
        assert_eq!(
            json!(found),
            json!([["mask", ["a"]], ["isMask", ["b", "c"]]])
        );
    }

    #[test]
    fn the_looks_of_a_text_and_a_painted_stroke_are_named() {
        let paint = json!({"type":"linear","stops":[]});
        let look = |id: &str, kind: &str, look: Value| {
            let mut n = json!({"id":id,"kind":kind,"fill":"#fff"});
            n.as_object_mut()
                .unwrap()
                .extend(look.as_object().unwrap().clone());
            n
        };
        let mut scene = json!({"diagnostics":[],"nodes":[
            look("a", "text", json!({"fill":paint})),
            look("b", "frame", json!({"fill":paint,"stroke":{"color":[]}})),
            look("c", "frame", json!({"stroke":{"color":[],"paint":paint}})),
            look("d", "text", json!({"textStroke":{},"textShadow":[{}]})),
        ]});
        report_canvas(&mut scene);
        let found = scene["diagnostics"].as_array().unwrap();
        let found: Vec<_> = found
            .iter()
            .map(|d| (&d["property"], &d["nodeIds"]))
            .collect();
        assert_eq!(
            json!(found),
            json!([["fill", ["a"]], ["stroke", ["c", "d"]], ["shadow", ["d"]]])
        );
    }
}
