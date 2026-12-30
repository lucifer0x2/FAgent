//! What a PNG of the Chromium backend lacks: it draws with Canvas2D, which knows no vectors and not
//! every property of a box.
use fagent_scene_input::scene_diagnostics::{left_out_by_canvas, CANVAS_NOT_DRAWN};
use serde_json::{json, Value};
use std::collections::HashSet;

pub(crate) const NOT_DRAWN: &str = "VECTOR_NOT_DRAWN";

/// The one diagnostic for all vectors of the picture of `root` that would be seen, or `None`. It
/// names the first of them. The web's own notice about a page begins with the code and a colon.
pub(crate) fn not_drawn(scene: &Value, root: &str) -> Option<String> {
    let shown = shown(scene, root);
    let nodes = scene["nodes"].as_array().into_iter().flatten();
    let mut vectors = nodes
        .filter(|n| n["kind"] == "vector")
        .filter_map(|n| n["id"].as_str())
        .filter(|id| shown.contains(id));
    let first = vectors.next()?;
    let missing = match 1 + vectors.count() {
        1 => "1 vector node is".to_owned(),
        count => format!("{count} vector nodes are"),
    };
    Some(format!(
        "{NOT_DRAWN} node={first} {missing} missing from {THIS_PNG}"
    ))
}

const THIS_PNG: &str = "this PNG: this server draws with Chromium. Start it with \
     RENDER_BACKEND=vello, or export SVG";

/// Those of `ids` that are `shown`, as `node=<first> <all> without <what>`.
fn without<'a>(
    shown: &HashSet<&str>,
    ids: impl IntoIterator<Item = &'a Value>,
    what: &str,
) -> Option<String> {
    let ids = ids.into_iter().filter_map(Value::as_str);
    let mut ids = ids.filter(|id| shown.contains(id));
    let first = ids.next()?;
    let nodes = match 1 + ids.count() {
        1 => "1 node is without its".to_owned(),
        count => format!("{count} nodes are without their"),
    };
    Some(format!("node={first} {nodes} {what}"))
}

/// Each property of boxes that the picture of `root` lacks where it would be seen, with a line that
/// says so. A vector is missing whole, which [`not_drawn`] says. The scene has the same as objects
/// ([`fagent_scene_input::scene_diagnostics::report_canvas`]).
pub(crate) fn properties_not_drawn(scene: &Value, root: &str) -> Vec<(&'static str, String)> {
    let shown = shown(scene, root);
    let left_out = left_out_by_canvas(scene).filter_map(|(property, ids)| {
        let nodes = without(&shown, ids, property)?;
        let line = format!("{CANVAS_NOT_DRAWN} {nodes} in {THIS_PNG}");
        Some((property, line))
    });
    left_out.collect()
}

/// The texts of a layout input that ask for more than Chromium measures. A scene of its server does
/// not have it either, and names only the first of them.
pub(crate) fn typed_texts(input: &Value) -> Vec<&Value> {
    let is_typed = |props: &Value| {
        let tags = |key: &str| props[key].as_object().is_some_and(|tags| !tags.is_empty());
        let skips = props["textDecoration"]["skipInk"] == true;
        tags("fontFeatures") || tags("fontVariations") || skips
    };
    let nodes = input["nodes"].as_array().into_iter().flatten();
    let texts = nodes.filter(|n| n["kind"] == "text" && is_typed(&n["props"]));
    texts.map(|n| &n["id"]).collect()
}

pub(crate) const NOT_MEASURED: &str = "TEXT_FEATURES_UNAVAILABLE";

/// The one line for all of these `texts` that a picture of `root` shows.
pub(crate) fn not_measured(scene: &Value, root: &str, texts: &Value) -> Option<String> {
    let texts = texts.as_array().into_iter().flatten();
    let settings = "fontFeatures, fontVariations or skipInk";
    let nodes = without(&shown(scene, root), texts, settings)?;
    Some(format!(
        "{NOT_MEASURED} {nodes} in this picture: this server measures text with Chromium. Start it \
         with RENDER_BACKEND=vello"
    ))
}

/// Adds [`not_drawn`] to the diagnostics of `scene`, for the picture of `exported` or else of the
/// whole frame. Only for scenes that Chromium paints.
pub(crate) fn append(scene: &mut Value, exported: Option<&str>) {
    let nodes = scene["nodes"].as_array();
    let frame = nodes.and_then(|nodes| nodes.first()?["id"].as_str());
    let root = exported.or(frame);
    let found = root.and_then(|root| not_drawn(scene, root));
    if let (Some(found), Some(all)) = (found, scene["diagnostics"].as_array_mut()) {
        all.push(json!(found));
    }
}

/// `root` and its descendants that paint: not `visible:false`, not faded out by `opacity:0`.
pub(crate) fn shown<'a>(scene: &'a Value, root: &str) -> HashSet<&'a str> {
    let mut shown = HashSet::new();
    // Scene nodes are in paint order, parents before children.
    for node in scene["nodes"].as_array().into_iter().flatten() {
        let Some(id) = node["id"].as_str() else {
            continue;
        };
        let inside = id == root
            || node["parentId"]
                .as_str()
                .is_some_and(|parent| shown.contains(parent));
        if inside && node["hidden"] != true && node["opacity"].as_f64() != Some(0.0) {
            shown.insert(id);
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, parent: Option<&str>, kind: &str) -> Value {
        json!({"id":id,"parentId":parent,"kind":kind,"opacity":1})
    }

    fn scene() -> Value {
        let mut hidden = node("hidden", Some("frame"), "vector");
        hidden["hidden"] = json!(true);
        let mut faded = node("faded", Some("frame"), "group");
        faded["opacity"] = json!(0);
        let mut ghost = node("ghost", Some("bar"), "vector");
        ghost["opacity"] = json!(0);
        json!({"diagnostics":["STATE_NOT_DECLARED"],"nodes":[node("frame", None, "frame"), hidden,
            faded, node("under", Some("faded"), "vector"), node("bar", Some("frame"), "frame"),
            node("search", Some("bar"), "vector"), node("bell", Some("bar"), "vector"), ghost,
            node("box", Some("frame"), "rectangle"), node("late", Some("frame"), "vector")]})
    }

    #[test]
    fn a_scene_is_reported_once_with_the_vectors_that_would_be_seen() {
        let mut scene = scene();
        append(&mut scene, None);
        assert_eq!(
            scene["diagnostics"],
            json!(["STATE_NOT_DECLARED",
                "VECTOR_NOT_DRAWN node=search 3 vector nodes are missing from this PNG: this server \
                 draws with Chromium. Start it with RENDER_BACKEND=vello, or export SVG"])
        );
        // An export draws a node without the faded group around it.
        scene["diagnostics"] = json!([]);
        append(&mut scene, Some("under"));
        let under = scene["diagnostics"][0].as_str().unwrap();
        assert!(under.starts_with("VECTOR_NOT_DRAWN node=under 1 vector node is"));
        let bar = not_drawn(&scene, "bar").unwrap();
        assert!(bar.starts_with("VECTOR_NOT_DRAWN node=search 2 vector nodes are"));
        let late = not_drawn(&scene, "late").unwrap();
        assert!(late.starts_with("VECTOR_NOT_DRAWN node=late 1 vector node is missing"));
        for none in ["hidden", "faded", "ghost", "box", "gone"] {
            assert_eq!(not_drawn(&scene, none), None, "{none}");
        }
    }

    #[test]
    fn a_property_is_reported_for_the_boxes_that_would_be_seen() {
        let mut scene = scene();
        for node in scene["nodes"].as_array_mut().unwrap() {
            let id = node["id"].as_str().unwrap();
            if ["hidden", "under", "bar", "box"].contains(&id) {
                node["kind"] = json!("rectangle");
                node["extraFills"] = json!([{"type":"conic"}]);
            } else if id == "search" {
                // A vector is missing with its blur.
                node["effects"] = json!([{"type":"blur","radius":4}]);
            }
        }
        let start = "CANVAS_NOT_DRAWN node=";
        let end = "in this PNG: this server draws with Chromium. Start it with \
                   RENDER_BACKEND=vello, or export SVG";
        for (root, expected) in [
            ("frame", Some("bar 2 nodes are without their fill")),
            ("under", Some("under 1 node is without its fill")),
            ("box", Some("box 1 node is without its fill")),
            ("search", None),
            ("hidden", None),
        ] {
            let expected = expected.map(|text| format!("{start}{text} {end}"));
            let expected = expected.map(|line| ("fill", line));
            let found = properties_not_drawn(&scene, root);
            assert_eq!(found, Vec::from_iter(expected), "{root}");
        }
    }

    #[test]
    fn a_scene_without_vectors_stays_as_it_is() {
        for nodes in [json!([node("frame", None, "frame")]), json!([])] {
            let mut scene = json!({"nodes":nodes,"diagnostics":[]});
            append(&mut scene, None);
            assert_eq!(scene["diagnostics"], json!([]));
        }
    }
}
