//! Blend modes in exported files: every mode works on what the renderer puts it on.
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

/// The element of `mode`, which must be the only one.
fn blended<'a>(doc: &'a Document<'_>, mode: &str) -> Node<'a, 'a> {
    let style = format!("mix-blend-mode:{mode}");
    let mut found = doc
        .descendants()
        .filter(|n| n.attribute("style") == Some(&style));
    let one = found.next().expect("nothing blends");
    assert!(found.next().is_none(), "{mode} is there twice");
    one
}

/// The IDs of the clips on `node` and right within it.
fn cuts(node: Node<'_, '_>) -> usize {
    let inside = std::iter::successors(Some(node), |n| n.first_element_child());
    inside.take_while(|n| n.has_attribute("clip-path")).count()
}

/// The nearest element around `node` that is a group for blend modes.
fn group<'a>(node: Node<'a, 'a>) -> Node<'a, 'a> {
    let is_group = |n: &Node<'_, '_>| {
        let style = n.attribute("style").unwrap_or_default();
        ["clip-path", "opacity", "filter"]
            .iter()
            .any(|a| n.has_attribute(*a))
            || style.contains("isolation")
            || style.contains("mix-blend-mode")
    };
    node.ancestors()
        .skip(1)
        .find(is_group)
        .expect("the file is one")
}

#[test]
fn what_blends_has_the_clips_of_open_frames_in_it() {
    let clip = json!({"clip":true,"radius":4});
    let badge = json!({"fill":"#ff0000","blendMode":"multiply"});
    let nodes = |badge: Value| {
        vec![
            node(
                "frame",
                None,
                "frame",
                json!({"fill":"#ffffff","clip":true}),
            ),
            node(
                "photo",
                Some("frame"),
                "rectangle",
                json!({"fill":"#00ff00"}),
            ),
            node("outer", Some("frame"), "frame", clip.clone()),
            node("a", Some("outer"), "rectangle", json!({"fill":"#0000ff"})),
            node("b", Some("outer"), "rectangle", json!({"fill":"#0000f0"})),
            node("inner", Some("outer"), "frame", clip.clone()),
            node("badge", Some("inner"), "rectangle", badge),
            node("c", Some("inner"), "rectangle", json!({"fill":"#0000e0"})),
        ]
    };
    let text = markup(nodes(badge));
    let doc = Document::parse(&text).unwrap();
    let badge = blended(&doc, "multiply");
    // Only the file is around it, and the frame, `outer` and `inner` cut it.
    assert!(group(badge).has_tag_name(("http://www.w3.org/2000/svg", "svg")));
    assert_eq!(cuts(badge), 3);
    // What lies between is cut as one: `a` with `b`, by the frame and by `outer`.
    let find = |id: &str| {
        doc.descendants()
            .find(|n| n.attribute("id") == Some(id))
            .unwrap()
    };
    let (a, b) = (find("a"), find("b"));
    assert_eq!(a.parent(), b.parent());
    let around = a.ancestors().filter(|n| n.has_attribute("clip-path"));
    assert_eq!(around.count(), 2);
    assert_eq!(
        find("c")
            .ancestors()
            .filter(|n| n.has_attribute("clip-path"))
            .count(),
        3
    );

    // Without a mode, and with one that says nothing, no element knows of any.
    let plain = markup(nodes(json!({"fill":"#ff0000"})));
    let normal = markup(nodes(json!({"fill":"#ff0000","blendMode":"normal"})));
    assert_eq!(plain, normal);
    assert!(!plain.contains("isolation") && !plain.contains("mix-blend"));
    assert_eq!(plain.matches("<g clip-path").count(), 3);
}

#[test]
fn a_group_keeps_what_blends_in_it() {
    let badge = |mode: &str| json!({"fill":"#ff0000","blendMode":mode});
    let blur = json!([{"type":"blur","radius":2}]);
    for look in [
        json!({"opacity":0.5}),
        json!({"effects":blur}),
        json!({"blendMode":"screen"}),
    ] {
        let text = markup(vec![
            // A mode of the root has nothing to work on.
            node(
                "frame",
                None,
                "frame",
                json!({"fill":"#ffffff","blendMode":"hue"}),
            ),
            node("group", Some("frame"), "frame", look.clone()),
            node("badge", Some("group"), "rectangle", badge("multiply")),
        ]);
        let doc = Document::parse(&text).unwrap();
        let around = group(blended(&doc, "multiply"));
        assert!(
            !around.is_root() && around.tag_name().name() == "g",
            "{look}: {text}"
        );
        assert!(!text.contains("hue"), "{text}");
        if let Some(mode) = look["blendMode"].as_str() {
            assert_eq!(around, blended(&doc, mode));
        }
    }
    // One fill that blends in a node that fades meets nothing: it is in a group for that.
    let own = json!([{"type":"solid","color":"#ff0000","blendMode":"darken"}]);
    let text = markup(vec![
        node("frame", None, "frame", json!({"fill":"#ffffff"})),
        node(
            "leaf",
            Some("frame"),
            "rectangle",
            json!({"opacity":0.5,"extraFills":own}),
        ),
    ]);
    let doc = Document::parse(&text).unwrap();
    assert_eq!(
        group(blended(&doc, "darken")).attribute("opacity"),
        Some("0.5")
    );
}

#[test]
fn fills_of_boxes_and_vectors_blend_one_by_one() {
    let extra =
        json!(["#00ff00", {"type":"solid","color":"#0000ff","blendMode":"overlay"}, "#111111"]);
    let vector = json!({"viewBox":[0,0,24,24],"fill":"#ff0000","extraFills":extra,
        "stroke":{"color":"#222222","width":2},"parts":[{"d":"M4 4h16v16z"},{"d":"M1 1h2","fill":"#333333"}]});
    let clips = json!({"clip":true});
    for (kind, look, order) in [
        (
            "rectangle",
            json!({"fill":"#ff0000","extraFills":extra}),
            vec!["#ff0000", "#00ff00", "#0000ff", "#111111"],
        ),
        (
            "vector",
            json!({"vector":vector}),
            vec![
                "#ff0000", "#00ff00", "#0000ff", "#111111", "none", "#333333",
            ],
        ),
    ] {
        let text = markup(vec![
            node("frame", None, "frame", json!({"fill":"#ffffff"})),
            node("open", Some("frame"), "frame", clips.clone()),
            node("one", Some("open"), kind, look),
        ]);
        let doc = Document::parse(&text).unwrap();
        let shape = |n: &Node<'_, '_>| ["rect", "path"].contains(&n.tag_name().name());
        let one = doc
            .descendants()
            .find(|n| n.attribute("id") == Some("one"))
            .unwrap();
        let shapes: Vec<_> = one.descendants().filter(shape).collect();
        let fills: Vec<_> = shapes
            .iter()
            .map(|n| n.attribute("fill").unwrap())
            .collect();
        assert_eq!(fills, order, "{kind}");
        let over = blended(&doc, "overlay");
        assert_eq!(cuts(over), 1, "{kind}");
        let inside: Vec<_> = over.descendants().filter(shape).collect();
        assert_eq!(inside, [shapes[2]], "{kind}");
        assert!(group(over).tag_name().name() == "svg", "{kind}");
        // A stroke goes over all fills.
        let stroked: Vec<_> = shapes.iter().map(|n| n.has_attribute("stroke")).collect();
        let line = shapes
            .iter()
            .position(|n| n.attribute("fill") == Some("none"));
        assert_eq!(stroked.iter().position(|is| *is), line);
    }
}
