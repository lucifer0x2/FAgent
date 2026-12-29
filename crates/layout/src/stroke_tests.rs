use super::*;
use serde_json::{Value, json};

fn scene(frame_props: Value) -> Scene {
    let input: LayoutInput = serde_json::from_value(json!({
        "schemaVersion": 1, "projectId": "p", "revision": 1, "frameId": "root",
        "viewport": {"width": 300, "height": 200},
        "nodes": [
            {"id": "root", "parentId": null, "kind": "frame", "props": {}},
            {"id": "box", "parentId": "root", "kind": "frame", "props": frame_props},
            {"id": "child", "parentId": "box", "kind": "rectangle",
             "props": {"x": 5, "y": 6, "width": 20, "height": 20}},
        ],
    }))
    .unwrap();
    match compute(&input, &MeasureCache::new()).unwrap() {
        LayoutStep::Ready { scene } => scene,
        LayoutStep::Pending { .. } => panic!("no text, must be ready"),
    }
}

fn bounds(scene: &Scene, id: &str) -> Bounds {
    scene
        .nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap()
        .bounds
        .clone()
}

fn column(stroke: Value, size: Value) -> Value {
    json!({"x": 10, "y": 10, "width": size, "height": size,
           "layout": {"mode": "column", "padding": 8}, "stroke": stroke})
}

#[test]
fn inside_stroke_takes_stack_space_like_a_css_border() {
    let stroke = json!({"color": "#000", "width": [1, 2, 3, 4]});
    let s = scene(column(stroke.clone(), json!(100)));
    let (parent, child) = (bounds(&s, "box"), bounds(&s, "child"));
    assert_eq!(child.x, parent.x + 4.0 + 8.0);
    assert_eq!(child.y, parent.y + 1.0 + 8.0);
    let hug = bounds(&scene(column(stroke, json!("hug"))), "box");
    assert_eq!(
        (hug.width, hug.height),
        (20.0 + 16.0 + 2.0 + 4.0, 20.0 + 16.0 + 1.0 + 3.0)
    );
}

#[test]
fn outside_stroke_is_paint_only() {
    let stroke = json!({"color": "#000", "width": [1, 2, 3, 4], "align": "outside"});
    let s = scene(column(stroke.clone(), json!(100)));
    let (parent, child) = (bounds(&s, "box"), bounds(&s, "child"));
    assert_eq!((child.x, child.y), (parent.x + 8.0, parent.y + 8.0));
    let hug = bounds(&scene(column(stroke, json!("hug"))), "box");
    assert_eq!((hug.width, hug.height), (36.0, 36.0));
}

#[test]
fn free_children_keep_authored_position() {
    let props = json!({"x": 10, "y": 10, "width": 100, "height": 100,
                       "layout": {"mode": "free"}, "stroke": {"color": "#000", "width": 3}});
    let s = scene(props);
    let (parent, child) = (bounds(&s, "box"), bounds(&s, "child"));
    assert_eq!((child.x, child.y), (parent.x + 5.0, parent.y + 6.0));
}

#[test]
fn scene_stroke_is_normalized_and_absent_without_width() {
    let s = scene(json!({"width": 50, "height": 50, "stroke": {"color": "#D0D5DD"}}));
    let node = s.nodes.iter().find(|n| n.id == "box").unwrap();
    let stroke = node.stroke.as_ref().unwrap();
    assert_eq!(stroke.color, ["#D0D5DD"; 4].map(String::from));
    assert_eq!((stroke.width, stroke.align.as_str()), ([1.0; 4], "inside"));
    let wire = serde_json::to_value(&s).unwrap();
    assert!(
        wire["nodes"][0].get("stroke").is_none(),
        "no key without stroke"
    );
    let none = scene(json!({"width": 50, "height": 50,
                            "stroke": {"color": "#000", "width": [0, 0, 0, 0]}}));
    assert!(none.nodes.iter().all(|n| n.stroke.is_none()));
    let stroke = wire["nodes"][1]["stroke"].as_object().unwrap();
    assert!(
        !stroke.contains_key("dash"),
        "a solid stroke has no dash key"
    );
}

#[test]
fn dash_is_paint_only() {
    let dashed = json!({"color": "#000", "width": [3, 3, 3, 3], "dash": [4, 2]});
    let s = scene(column(dashed, json!("hug")));
    let node = s.nodes.iter().find(|n| n.id == "box").unwrap();
    assert_eq!(node.stroke.as_ref().unwrap().dash, Some([4.0, 2.0]));
    let wire = serde_json::to_value(&s).unwrap();
    assert_eq!(wire["nodes"][1]["stroke"]["dash"], json!([4.0, 2.0]));
    let solid = scene(column(json!({"color": "#000", "width": 3}), json!("hug")));
    for id in ["box", "child"] {
        let (a, b) = (bounds(&s, id), bounds(&solid, id));
        assert_eq!(
            (a.x, a.y, a.width, a.height),
            (b.x, b.y, b.width, b.height),
            "{id}"
        );
    }
}

#[test]
fn an_empty_or_null_dash_is_a_solid_stroke_without_a_scene_dash() {
    // `[]` is how an override clears a master dash; per-side widths are fine without a dash.
    for dash in [json!([]), Value::Null] {
        let stroke = json!({"color": "#000", "width": [1, 2, 3, 4], "dash": dash});
        let s = scene(column(stroke, json!("hug")));
        let node = s.nodes.iter().find(|n| n.id == "box").unwrap();
        assert_eq!(node.stroke.as_ref().unwrap().dash, None, "{dash}");
        let wire = serde_json::to_value(&s).unwrap();
        assert!(wire["nodes"][1]["stroke"].get("dash").is_none(), "{dash}");
    }
}

#[test]
fn rejects_non_finite_width_and_unknown_align() {
    for stroke in [
        json!({"color": "#000", "width": -1}),
        json!({"color": "#000", "align": "middle"}),
        json!({"color": "#000", "dash": [0, 2]}),
        json!({"color": "#000", "dash": [1e-46, 2]}),
        json!({"color": "#000", "dash": [10001, 2]}),
        json!({"color": "#000", "width": [1, 2], "dash": [4, 2]}),
        json!({"color": ["#000", "#fff"], "dash": [4, 2]}),
    ] {
        let input: LayoutInput = serde_json::from_value(json!({
            "schemaVersion": 1, "projectId": "p", "revision": 1, "frameId": "f",
            "viewport": {"width": 10, "height": 10},
            "nodes": [{"id": "f", "parentId": null, "kind": "frame", "props": {"stroke": stroke}}],
        }))
        .unwrap();
        assert_eq!(
            compute(&input, &MeasureCache::new()).unwrap_err().code,
            "LAYOUT_INVALID"
        );
    }
}

/// P08a conditional AC: Taffy padding per side = padding + inside stroke; hug adds both.
#[test]
fn inside_stroke_adds_to_per_side_padding() {
    let props = |size: Value, align: &str| {
        json!({"x": 10, "y": 10, "width": size, "height": size,
            "layout": {"mode": "column", "padding": [8, 16, 24, 32],
                       "align": align, "justify": align},
            "stroke": {"color": "#000", "width": [1, 2, 3, 4]}})
    };
    let s = scene(props(json!("hug"), "start"));
    let (parent, child) = (bounds(&s, "box"), bounds(&s, "child"));
    assert_eq!((child.x - parent.x, child.y - parent.y), (36.0, 9.0));
    assert_eq!(
        (parent.width, parent.height),
        (74.0, 56.0) // 20 + 16 + 32 + 2 + 4, 20 + 8 + 24 + 1 + 3
    );
    // Centered within the box less padding and stroke: x 36 + (100-36-18-20)/2, y 9 + (100-9-27-20)/2.
    let s = scene(props(json!(100), "center"));
    let (parent, child) = (bounds(&s, "box"), bounds(&s, "child"));
    assert_eq!((child.x - parent.x, child.y - parent.y), (49.0, 31.0));
}

fn node<'a>(scene: &'a Scene, id: &str) -> &'a SceneNode {
    scene.nodes.iter().find(|n| n.id == id).unwrap()
}

#[test]
fn a_stroke_list_reserves_the_per_side_maximum_of_its_inside_widths() {
    let list = json!([
        {"color": "#000", "width": [1, 2, 3, 4]},
        {"color": "#f00", "width": 3},
        {"color": "#00f", "width": 10, "align": "outside"},
    ]);
    let s = scene(column(list, json!("hug")));
    let (parent, child) = (bounds(&s, "box"), bounds(&s, "child"));
    // Insets [3, 3, 3, 4]: the widest inside entry per side, the outside one reserves nothing.
    assert_eq!((child.x - parent.x, child.y - parent.y), (12.0, 11.0));
    assert_eq!(
        (parent.width, parent.height),
        (20.0 + 16.0 + 3.0 + 4.0, 42.0)
    );
    let box_node = node(&s, "box");
    assert_eq!(box_node.stroke.as_ref().unwrap().color[0], "#000");
    let extras: Vec<_> = box_node.extra_strokes.iter().map(|s| &s.color[0]).collect();
    assert_eq!(extras, ["#f00", "#00f"]);
    let wire = serde_json::to_value(&s).unwrap();
    assert_eq!(wire["nodes"][1]["extraStrokes"][1]["align"], "outside");
    assert_eq!(box_node.strokes().count(), 3);
}

#[test]
fn a_one_entry_list_builds_the_same_scene_node_as_the_object() {
    let one = json!({"color": "#000", "width": 2, "dash": [4, 2]});
    let a = scene(column(one.clone(), json!("hug")));
    let b = scene(column(json!([one]), json!("hug")));
    for id in ["box", "child"] {
        let (a, b) = (node(&a, id), node(&b, id));
        assert_eq!(
            serde_json::to_string(a).unwrap(),
            serde_json::to_string(b).unwrap()
        );
    }
    assert!(
        serde_json::to_value(&a).unwrap()["nodes"][1]
            .get("extraStrokes")
            .is_none()
    );
}

#[test]
fn an_object_stroke_serializes_as_before_so_input_hashes_keep() {
    // The source scene key hashes the serialized input: an object must not become a list.
    let one = json!({"color": "#000", "width": 2, "align": "outside"});
    let props: Props = serde_json::from_value(json!({"stroke": one.clone()})).unwrap();
    assert!(matches!(props.stroke, Some(StrokeProp::One(_))));
    let input: StrokeInput = serde_json::from_value(one).unwrap();
    assert_eq!(
        serde_json::to_string(&props.stroke).unwrap(),
        serde_json::to_string(&input).unwrap()
    );
    let list: Props = serde_json::from_value(json!({"stroke": []})).unwrap();
    assert!(matches!(list.stroke, Some(StrokeProp::Many(ref v)) if v.is_empty()));
}

#[test]
fn zero_width_entries_are_dropped_and_an_empty_list_paints_nothing() {
    let list = json!([{"color": "#000", "width": 0}, {"color": "#f00", "width": 2},
                      {"color": "#0f0", "width": [0, 0, 0, 0]}]);
    let s = scene(column(list, json!(100)));
    let n = node(&s, "box");
    assert_eq!(n.stroke.as_ref().unwrap().color[0], "#f00");
    assert!(n.extra_strokes.is_empty());
    let none = scene(column(json!([]), json!(100)));
    let wire = serde_json::to_value(&none).unwrap();
    assert!(wire["nodes"][1].get("stroke").is_none());
    assert!(wire["nodes"][1].get("extraStrokes").is_none());
}

#[test]
fn rejects_more_than_four_strokes_or_a_bad_entry() {
    let ok = json!({"color": "#000"});
    for stroke in [
        json!([ok, ok, ok, ok, ok]),
        json!([ok, {"color": "#000", "width": -1}]),
    ] {
        let input: LayoutInput = serde_json::from_value(json!({
            "schemaVersion": 1, "projectId": "p", "revision": 1, "frameId": "f",
            "viewport": {"width": 10, "height": 10},
            "nodes": [{"id": "f", "parentId": null, "kind": "frame", "props": {"stroke": stroke}}],
        }))
        .unwrap();
        assert_eq!(
            compute(&input, &MeasureCache::new()).unwrap_err().code,
            "LAYOUT_INVALID"
        );
    }
}

/// `dash` stays the first pair, which is all that a renderer without the other fields knows.
#[test]
fn a_scene_has_the_rest_of_a_pattern_beside_its_first_pair() {
    let stroke = |more: Value| {
        let mut stroke = json!({"color": "#000", "width": 2});
        let more = more.as_object().unwrap().clone();
        stroke.as_object_mut().unwrap().extend(more);
        let s = scene(column(stroke, json!(50)));
        let node = node(&s, "box").stroke.clone().unwrap();
        assert!(node.valid_dash());
        let mut wire = serde_json::to_value(&node).unwrap();
        for known in ["color", "width", "align"] {
            wire.as_object_mut().unwrap().remove(known);
        }
        (wire, node)
    };
    let (wire, long) = stroke(
        json!({"dash": [6, 2, 1, 2], "dashOffset": -2.5, "cap": "round", "align": "center"}),
    );
    assert_eq!(
        wire,
        json!({"dash": [6.0, 2.0], "dashes": [6.0, 2.0, 1.0, 2.0], "dashOffset": -2.5, "cap": "round"})
    );
    let dashes = long.uniform_dash().unwrap();
    assert_eq!(
        (dashes.lengths(), dashes.offset()),
        (&[6.0, 2.0, 1.0, 2.0][..], 8.5)
    );
    // What says nothing new is not there.
    let (wire, _) = stroke(json!({"dash": [6, 2], "dashOffset": 0, "cap": "butt"}));
    assert_eq!(wire, json!({"dash": [6.0, 2.0]}));
    let (wire, solid) = stroke(json!({"dash": [], "dashOffset": 4, "cap": "square"}));
    assert_eq!(wire, json!({}));
    assert!(solid.uniform_dash().is_none());
}

#[test]
fn a_pattern_has_up_to_four_pairs_and_an_offset_within_limits() {
    let read = |more: Value| -> Result<(), LayoutError> {
        let mut stroke = json!({"color": "#000"});
        let more = more.as_object().unwrap().clone();
        stroke.as_object_mut().unwrap().extend(more);
        let stroke: StrokeInput = serde_json::from_value(stroke).map_err(|e| LayoutError {
            code: "shape".into(),
            message: e.to_string(),
        })?;
        stroke.check()
    };
    assert!(read(json!({"dash": [1, 1, 1, 1, 1, 1, 1, 1], "dashOffset": 100_000})).is_ok());
    for (bad, code) in [
        (json!({"dash": [1, 2, 3]}), "shape"),
        (json!({"dash": [1, 1, 1, 1, 1, 1, 1, 1, 1, 1]}), "shape"),
        (json!({"dash": [1, 2, 0, 1]}), "LAYOUT_INVALID"),
        (
            json!({"dash": [1, 2], "dashOffset": 100_001}),
            "LAYOUT_INVALID",
        ),
    ] {
        assert_eq!(read(bad.clone()).unwrap_err().code, code, "{bad}");
    }
}
