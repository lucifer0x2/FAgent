//! Turned, mirrored and repeated nodes in exported files. How they look is in `web/tests/turns-smoke.mjs`.
use super::scene_to_svg;
use roxmltree::{Document, Node};
use serde_json::{json, Value};
use std::collections::HashMap;

fn node(id: &str, parent: Option<&str>, look: Value) -> Value {
    let mut node = json!({"id":id,"parentId":parent,"kind":"frame","lines":[],"fontSize":16,
        "bounds":{"x":10,"y":20,"width":40,"height":20},"fill":"#ff0000"});
    let look = look.as_object().unwrap().clone();
    node.as_object_mut().unwrap().extend(look);
    node
}

fn markup(nodes: Vec<Value>) -> String {
    let look = json!({"bounds":{"x":0,"y":0,"width":100,"height":80},"clip":true});
    let nodes: Vec<Value> = std::iter::once(node("root", None, look))
        .chain(nodes)
        .collect();
    let scene = json!({"nodes":nodes,"fonts":[]});
    let svg = scene_to_svg(&scene, &HashMap::new(), true).unwrap();
    svg.markup
}

fn by_id<'a>(doc: &'a Document<'_>, id: &str) -> Node<'a, 'a> {
    let found = doc.descendants().find(|n| n.attribute("id") == Some(id));
    found.unwrap_or_else(|| panic!("no {id}"))
}

fn first<'a, 'd>(node: Node<'a, 'd>) -> Node<'a, 'd> {
    node.first_element_child().unwrap()
}

#[test]
fn a_turn_is_a_transform_about_the_middle_of_the_box() {
    for (look, transform) in [
        (json!({"rotate":30}), "rotate(30 30 30)"),
        (json!({"rotate":-12.5}), "rotate(-12.5 30 30)"),
        (
            json!({"flip":"x"}),
            "translate(30 30) scale(-1 1) translate(-30 -30)",
        ),
        (
            json!({"rotate":90,"flip":"xy"}),
            "translate(30 30) rotate(90) scale(-1 -1) translate(-30 -30)",
        ),
    ] {
        let svg = markup(vec![
            node("a", Some("root"), look.clone()),
            node("b", Some("a"), json!({"fill":"#00ff00"})),
        ]);
        let doc = Document::parse(&svg).unwrap();
        let group = first(by_id(&doc, "a"));
        assert_eq!(group.attribute("transform"), Some(transform), "{look}");
        // With what is in it, all where layout has it.
        let inner = first(by_id(&doc, "b"));
        assert!(inner.ancestors().any(|n| n == group));
        assert_eq!(
            (inner.attribute("x"), inner.attribute("y")),
            (Some("10"), Some("20"))
        );
        assert!(!svg.contains("isolation"));
    }
    let upright = markup(vec![node("a", Some("root"), json!({}))]);
    assert!(!upright.contains("transform"));
}

/// The filter, the mask and the opacity are in the turn; they hold all that is seen there.
#[test]
fn what_is_done_to_a_layer_turns_with_it() {
    let look = json!({"rotate":90,"opacity":0.5,"mask":"#000","blendMode":"multiply",
        "effects":[{"type":"blur","radius":2}]});
    let svg = markup(vec![node("a", Some("root"), look)]);
    let doc = Document::parse(&svg).unwrap();
    let blended = first(by_id(&doc, "a"));
    assert_eq!(blended.attribute("style"), Some("mix-blend-mode:multiply"));
    let turned = first(blended);
    assert_eq!(turned.attribute("transform"), Some("rotate(90 30 30)"));
    let group = turned
        .children()
        .find(|n| n.has_attribute("filter"))
        .unwrap();
    assert!(group.has_attribute("mask") && group.has_attribute("opacity"));
    let mask = turned.children().find(|n| n.has_tag_name("mask")).unwrap();
    // The picture of 100 × 80 px, as it is before it is turned about 30, 30: from -20 to 60 across and
    // from -40 to 60 down, and 6 px more for the blur.
    let of = |name: &str| mask.attribute(name).unwrap().parse::<f64>().unwrap();
    assert_eq!(
        ["x", "y", "width", "height"].map(of),
        [-6.0, -46.0, 92.0, 112.0]
    );
}

#[test]
fn copies_refer_to_the_node_and_are_in_its_group() {
    let linear = json!({"type":"linear","count":3,"offset":[12.5,-4]});
    let look = json!({"repeat":linear,"opacity":0.5,"rotate":10});
    let svg = markup(vec![
        node("a", Some("root"), look),
        node("b", Some("a"), json!({})),
    ]);
    let doc = Document::parse(&svg).unwrap();
    let turned = first(by_id(&doc, "a"));
    let group = first(turned);
    assert_eq!(group.attribute("opacity"), Some("0.5"));
    let parts: Vec<Node> = group.children().collect();
    let id = parts[0].attribute("id").unwrap();
    assert!(by_id(&doc, "b").ancestors().any(|n| n == parts[0]));
    let places: Vec<_> = parts[1..]
        .iter()
        .map(|n| {
            (
                n.tag_name().name(),
                n.attribute("href"),
                n.attribute("transform"),
            )
        })
        .collect();
    let href = format!("#{id}");
    assert_eq!(
        places,
        [
            ("use", Some(&*href), Some("translate(12.5 -4)")),
            ("use", Some(&*href), Some("translate(25 -8)")),
        ]
    );
    let radial = json!({"repeat":{"type":"radial","count":7,"center":[0,2]}});
    let svg = markup(vec![node("a", Some("root"), radial)]);
    assert!(svg.contains("transform=\"rotate(51.429 10 60)\""));
    assert!(svg.contains("transform=\"rotate(308.571 10 60)\""));
    let fan = json!({"repeat":{"type":"radial","count":3,"angle":-10}});
    let svg = markup(vec![node("a", Some("root"), fan)]);
    assert!(svg.contains("transform=\"rotate(-20 30 30)\""));
}

/// What blends in a turned or repeated node ends there, and an open clip around it cuts it as one.
#[test]
fn a_turned_node_is_a_group_for_what_blends_in_it() {
    let tint = json!({"fill":"#00ff00","blendMode":"multiply"});
    for look in [
        json!({"rotate":30}),
        json!({"repeat":{"type":"linear","count":2,"offset":[1,1]}}),
    ] {
        let svg = markup(vec![
            node("a", Some("root"), look),
            node("b", Some("a"), tint.clone()),
        ]);
        let doc = Document::parse(&svg).unwrap();
        let group = first(by_id(&doc, "a"));
        assert_eq!(group.attribute("style"), Some("isolation:isolate"));
        // The clip of the root is around it, once.
        assert_eq!(svg.matches("clip-path=").count(), 1);
    }
    let svg = markup(vec![
        node(
            "a",
            Some("root"),
            json!({"fill":"#0000ff","rotate":30,"blendMode":"screen"}),
        ),
        node("b", Some("root"), tint),
    ]);
    let doc = Document::parse(&svg).unwrap();
    let own = first(by_id(&doc, "a"));
    // Cut in the space of the frame, before it blends.
    assert!(own.has_attribute("clip-path"));
    assert_eq!(own.attribute("style"), Some("mix-blend-mode:screen"));
    assert!(first(own).has_attribute("transform"));
}
