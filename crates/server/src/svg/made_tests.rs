//! Noise, patterns, meshes and textures as markup, parsed back with roxmltree; no browser. How they
//! look is in `web/tests/textures-smoke.mjs`.
use super::scene_to_svg;
use serde_json::{json, Value};
use std::collections::HashMap;

fn node(id: &str, parent: Option<&str>, b: [f64; 4], look: Value) -> Value {
    let mut node = json!({"id":id,"parentId":parent,"kind":"rectangle",
        "bounds":{"x":b[0],"y":b[1],"width":b[2],"height":b[3]},"fill":"transparent"});
    let look = look.as_object().unwrap().clone();
    node.as_object_mut().unwrap().extend(look);
    node
}

/// A frame of 200 × 100 with `nodes`, and a tile of 20 × 10 beside it with a blurred dot in it.
fn svg(nodes: Vec<Value>) -> String {
    let blur = json!([{"type":"blur","radius":1}]);
    let mut all = vec![
        node(
            "frame",
            None,
            [0.0, 0.0, 200.0, 100.0],
            json!({"fill":"#ffffff"}),
        ),
        node(
            "tile",
            Some("frame"),
            [300.0, 40.0, 20.0, 10.0],
            json!({"fill":"#e0e7ff","opacity":0}),
        ),
        node(
            "dot",
            Some("tile"),
            [304.0, 42.0, 5.0, 5.0],
            json!({"fill":"#4338ca","effects":blur}),
        ),
    ];
    all.extend(nodes);
    let scene = json!({"nodes":all,"fonts":[]});
    scene_to_svg(&scene, &HashMap::new(), true).unwrap().markup
}

fn painted(paint: Value) -> Value {
    let look = json!({ "extraFills": [paint] });
    node("a", Some("frame"), [10.0, 20.0, 100.0, 50.0], look)
}

fn all<'a>(doc: &'a roxmltree::Document, tag: &str) -> Vec<roxmltree::Node<'a, 'a>> {
    let named = |n: &roxmltree::Node| n.tag_name().name() == tag;
    doc.descendants().filter(named).collect()
}

fn attributes<'a>(node: &roxmltree::Node<'a, 'a>, names: &[&str]) -> Vec<&'a str> {
    let of = |name: &&str| node.attribute(*name).unwrap_or("-");
    names.iter().map(of).collect()
}

const AREA: &[&str] = &["x", "y", "width", "height"];

#[test]
fn noise_is_a_tile_and_a_mesh_covers_the_box() {
    let noise = json!({"type":"noise","size":2});
    let mesh = json!({"type":"mesh","points":[[0,0,"#fff"],[1,0,"#000"],[0,1,"#f00"]]});
    for (paint, area) in [
        (noise, ["10", "20", "256", "256"]),
        (mesh, ["10", "20", "100", "50"]),
    ] {
        let markup = svg(vec![painted(paint)]);
        let doc = roxmltree::Document::parse(&markup).unwrap();
        let [pattern] = all(&doc, "pattern")[..] else {
            panic!("{markup}")
        };
        assert_eq!(attributes(&pattern, AREA), area);
        let image = pattern.first_element_child().unwrap();
        assert_eq!(attributes(&image, AREA), area);
        assert_eq!(image.attribute("preserveAspectRatio"), Some("none"));
        let href = image.attribute("href").unwrap();
        assert!(href.starts_with("data:image/png;base64,iVBORw0KGgo"));
    }
}

#[test]
fn a_pattern_has_the_elements_of_its_node() {
    let paint =
        json!({"type":"pattern","nodeId":"tile","scale":2,"gap":4,"offset":"row","opacity":0.5});
    let markup = svg(vec![painted(paint)]);
    let doc = roxmltree::Document::parse(&markup).unwrap();
    let [pattern] = all(&doc, "pattern")[..] else {
        panic!("{markup}")
    };
    // Two rows, the second one half a tile on.
    assert_eq!(attributes(&pattern, AREA), ["10", "20", "44", "48"]);
    let places = pattern
        .descendants()
        .filter(|n| n.tag_name().name() == "use");
    let places: Vec<_> = places.map(|n| n.attribute("transform").unwrap()).collect();
    assert_eq!(
        places,
        [
            "translate(10 20) scale(2) translate(-300 -40)",
            "translate(32 44) scale(2) translate(-300 -40)",
            "translate(-12 44) scale(2) translate(-300 -40)"
        ]
    );
    // What it repeats is beside it, for every pattern of that node.
    let mut uses = pattern.descendants().filter_map(|n| n.attribute("href"));
    let tile = uses.next().unwrap().strip_prefix('#');
    let mut all_of_it = doc.descendants();
    let tile = all_of_it.find(|n| n.attribute("id") == tile).unwrap();
    let fills = |of: roxmltree::Node| -> Vec<String> {
        let shapes = of.descendants().filter_map(|n| n.attribute("fill"));
        shapes
            .filter(|fill| fill.starts_with('#'))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(fills(tile), ["#e0e7ff", "#4338ca"], "each written once");
    let faded: Vec<_> = pattern
        .descendants()
        .filter_map(|n| n.attribute("opacity"))
        .collect();
    assert_eq!(faded, ["0.5"], "of the paint, not of the node");
    assert!(
        all(&doc, "g")
            .iter()
            .filter(|g| g.attribute("id") == Some("tile"))
            .count()
            == 1
    );
    // Its filter has the tile in it, which is not in the picture of the file.
    let [filter] = tile
        .descendants()
        .filter(|n| n.tag_name().name() == "filter")
        .collect::<Vec<_>>()[..]
    else {
        panic!("{markup}")
    };
    assert_eq!(attributes(&filter, AREA), ["296", "36", "28", "18"]);

    // One that is not there or takes no space paints nothing.
    let empty = node(
        "empty",
        Some("frame"),
        [0.0, 0.0, 0.0, 9.0],
        json!({"fill":"#ff0000"}),
    );
    for id in ["elsewhere", "empty"] {
        let user = painted(json!({"type":"pattern","nodeId":id}));
        let markup = svg(vec![empty.clone(), user]);
        assert!(!markup.contains("<pattern"), "{markup}");
    }
}

#[test]
fn a_texture_is_a_filter_with_the_noise_that_vello_draws() {
    let texture = json!({"type":"texture","size":4,"radius":6});
    let blur = json!({"type":"blur","radius":2});
    let look = |effects: Value| json!({"fill":"#334155","opacity":0.5,"effects":effects});
    let markup = svg(vec![
        node(
            "a",
            Some("frame"),
            [10.0, 20.0, 100.0, 50.0],
            look(json!([blur, texture])),
        ),
        node(
            "b",
            Some("frame"),
            [10.0, 20.0, 100.0, 50.0],
            look(json!([{"type":"dither","size":4}])),
        ),
    ]);
    let doc = roxmltree::Document::parse(&markup).unwrap();
    let filters = all(&doc, "filter");
    let filter = filters.iter().find(|f| f.children().count() > 1).unwrap();
    let steps: Vec<_> = filter
        .children()
        .map(|step| step.tag_name().name())
        .collect();
    assert_eq!(
        steps,
        ["feGaussianBlur", "feTurbulence", "feDisplacementMap"]
    );
    let steps: Vec<_> = filter.children().collect();
    assert_eq!(
        attributes(&steps[1], &["type", "baseFrequency", "numOctaves"]),
        ["fractalNoise", "0.125", "3"]
    );
    // What is moved is the blurred one.
    assert_eq!(steps[2].attribute("in"), steps[0].attribute("result"));
    assert_eq!(steps[2].attribute("in2"), steps[1].attribute("result"));
    assert_eq!(steps[2].attribute("scale"), Some("12"));
    // The noise begins at the corner of the node, which is where the filter's user space does.
    let named = format!("url(#{})", filter.attribute("id").unwrap());
    let group = doc
        .descendants()
        .find(|n| n.attribute("filter") == Some(&*named))
        .unwrap();
    assert_eq!(
        attributes(&group, &["transform", "opacity"]),
        ["translate(10 20)", "0.5"]
    );
    let inner = group.first_element_child().unwrap();
    assert_eq!(inner.attribute("transform"), Some("translate(-10 -20)"));
    // Effects on pixels are left out, and the file says so.
    let b = doc
        .descendants()
        .find(|n| n.attribute("id") == Some("b"))
        .unwrap();
    assert!(b.descendants().all(|n| n.attribute("filter").is_none()));
}
