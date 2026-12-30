//! Masks in exported files.
use super::scene_to_svg;
use roxmltree::{Document, Node};
use serde_json::{json, Value};
use std::collections::HashMap;

fn node(id: &str, parent: Option<&str>, kind: &str, look: Value) -> Value {
    let mut node = json!({"id":id,"parentId":parent,"kind":kind,"lines":[],"fontSize":16,
        "bounds":{"x":0,"y":0,"width":40,"height":40},"fill":"transparent"});
    let look = look.as_object().unwrap().clone();
    node.as_object_mut().unwrap().extend(look);
    node
}

fn markup(nodes: Vec<Value>) -> String {
    let scene = json!({"nodes":nodes,"fonts":[]});
    let svg = scene_to_svg(&scene, &HashMap::new(), true).unwrap();
    svg.markup
}

fn by_id<'a>(doc: &'a Document<'_>, id: &str) -> Node<'a, 'a> {
    let found = doc.descendants().find(|n| n.attribute("id") == Some(id));
    found.unwrap_or_else(|| panic!("no {id}"))
}

/// The `<mask>` that `node` is seen through.
fn mask_of<'a>(doc: &'a Document<'_>, node: Node<'_, '_>) -> Node<'a, 'a> {
    let url = node.attribute("mask").expect("it has no mask");
    by_id(doc, url.trim_start_matches("url(#").trim_end_matches(')'))
}

#[test]
fn a_node_with_a_mask_is_one_group_behind_the_box_of_its_paint() {
    let fade = json!({"type":"linear","angle":90,"stops":[[0,"#000"],[1,"#0000"]]});
    let look = json!({"fill":"#ff0000","mask":fade,"opacity":0.5,"blendMode":"multiply",
        "effects":[{"type":"blur","radius":4}]});
    let svg = markup(vec![
        node("frame", None, "frame", json!({})),
        node("a", Some("frame"), "rectangle", look),
    ]);
    let doc = Document::parse(&svg).unwrap();
    let group = by_id(&doc, "a")
        .descendants()
        .find(|n| n.has_attribute("mask"))
        .unwrap();
    // A browser applies them in this order, all before the mode of the element around them.
    for attribute in ["filter", "mask", "opacity"] {
        assert!(group.has_attribute(attribute), "{attribute}: {svg}");
    }
    let around = group.parent_element().unwrap();
    assert_eq!(around.attribute("style"), Some("mix-blend-mode:multiply"));
    let mask = mask_of(&doc, group);
    assert_eq!(mask.attribute("style"), Some("mask-type:alpha"));
    let painted = mask
        .descendants()
        .filter(|n| n.has_tag_name("rect"))
        .collect::<Vec<_>>();
    assert_eq!(painted.len(), 1);
    assert!(painted[0]
        .attribute("fill")
        .unwrap()
        .starts_with("url(#oc-gradient"));
    // Twelve px around the file may blur into it.
    assert_eq!(
        [mask.attribute("x"), mask.attribute("width")],
        [Some("-12"), Some("64")]
    );
}

/// The filter of a texture begins at the corner of the node, and a mask in the file.
#[test]
fn a_mask_is_around_the_moved_filter_of_a_texture() {
    let look = json!({"fill":"#ff0000","mask":"#00000080","opacity":0.5,
        "bounds":{"x":7,"y":9,"width":20,"height":20},
        "effects":[{"type":"blur","radius":2},{"type":"texture","size":4,"radius":3}]});
    let svg = markup(vec![
        node("frame", None, "frame", json!({})),
        node("a", Some("frame"), "rectangle", look),
    ]);
    let doc = Document::parse(&svg).unwrap();
    let masked = by_id(&doc, "a")
        .descendants()
        .find(|n| n.has_attribute("mask"))
        .unwrap();
    assert!(!masked.has_attribute("transform") && !masked.has_attribute("filter"));
    let inside = masked.first_element_child().unwrap();
    assert_eq!(inside.attribute("transform"), Some("translate(7 9)"));
    assert!(inside.has_attribute("filter") && inside.has_attribute("opacity"));
    // Six px of the blur, and three that the texture moves it.
    let mask = mask_of(&doc, masked);
    assert_eq!(mask.attribute("x"), Some("-9"), "{svg}");
}

#[test]
fn siblings_are_in_a_group_behind_the_node_that_masks_them() {
    let red = json!({"fill":"#ff0000"});
    let mut hidden = node("off", Some("frame"), "rectangle", json!({"isMask":"alpha"}));
    hidden["hidden"] = json!(true);
    let mut nodes = vec![
        node("frame", None, "frame", json!({"clip":true})),
        node("below", Some("frame"), "rectangle", red.clone()),
        node(
            "one",
            Some("frame"),
            "rectangle",
            json!({"fill":"#fff","radius":20,"isMask":"alpha","blendMode":"hue"}),
        ),
        node(
            "b",
            Some("frame"),
            "rectangle",
            json!({"fill":"#00ff00","blendMode":"multiply"}),
        ),
        hidden,
        node("c", Some("frame"), "rectangle", red.clone()),
        node("two", Some("frame"), "frame", json!({"isMask":"luminance"})),
        node("in-two", Some("two"), "rectangle", json!({"fill":"#fff"})),
        node("d", Some("frame"), "rectangle", red.clone()),
    ];
    let svg = markup(nodes.clone());
    let doc = Document::parse(&svg).unwrap();
    let within = |id: &str| {
        by_id(&doc, id)
            .ancestors()
            .filter(|n| n.has_attribute("mask"))
            .collect::<Vec<_>>()
    };
    assert!(within("below").is_empty());
    let (first, second) = (within("b"), within("d"));
    assert_eq!((first.len(), second.len()), (1, 1));
    assert_eq!(within("c"), first, "a hidden mask is none");
    for (group, by, kind) in [(first[0], "one", "alpha"), (second[0], "two", "luminance")] {
        let mask = mask_of(&doc, group);
        assert_eq!(
            mask.attribute("style"),
            Some(format!("mask-type:{kind}").as_str())
        );
        let inside: Vec<_> = by_id(&doc, by).ancestors().collect();
        assert!(inside.contains(&mask), "{by} is not drawn anywhere else");
    }
    assert!(
        !svg.contains("mix-blend-mode:hue"),
        "there is nothing to blend a mask with"
    );
    // The clip of the frame is around all of it: what is masked is a group, so nothing opens it.
    let clips = doc.descendants().filter(|n| n.has_attribute("clip-path"));
    assert_eq!(clips.count(), 1);

    // With nothing after it, a mask leaves nothing.
    nodes.truncate(3);
    let svg = markup(nodes);
    assert!(!svg.contains("mask"), "{svg}");
}

/// An icon alone is a file in the units of its view box.
#[test]
fn the_mask_of_an_icon_has_the_units_of_the_file() {
    let ring = json!({"type":"radial","radius":10,"stops":[[0,"#000"],[1,"#0000"]]});
    let look =
        json!({"vector":{"viewBox":[0,0,20,20],"parts":[{"d":"M0 0h20v20H0z"}]},"mask":ring});
    let svg = markup(vec![node("icon", None, "vector", look)]);
    let doc = Document::parse(&svg).unwrap();
    let mask = doc.descendants().find(|n| n.has_tag_name("mask")).unwrap();
    let painted = mask.descendants().find(|n| n.has_tag_name("rect")).unwrap();
    assert_eq!(painted.attribute("width"), Some("20"));
    let gradient = mask
        .descendants()
        .find(|n| n.has_tag_name("radialGradient"))
        .unwrap();
    let transform = gradient.attribute("gradientTransform").unwrap();
    assert!(
        transform.starts_with("matrix(0.5 0 0 0.5 0 0)"),
        "{transform}"
    );
}
