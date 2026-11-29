//! `visible:false` takes no layout space (FB-18): zero bounds at the parent origin.
use super::*;
use crate::stack_tests::{input, node, rect, run, scene};
use serde_json::{Value, json};
use taffy::prelude::*;

/// Pins the taffy behaviour the scene builder relies on: a `Display::None` child leaves
/// the flex line (no gap, no size), its subtree lays out as zero boxes at (0, 0) and its
/// measured leaves are never asked for a size.
#[test]
fn taffy_display_none_is_a_zero_box_at_the_origin_and_never_measured() {
    let mut tree: TaffyTree<usize> = TaffyTree::new();
    let fixed = |w: f32| Style {
        size: Size {
            width: length(w),
            height: length(10.0),
        },
        ..Default::default()
    };
    let a = tree.new_leaf(fixed(10.0)).unwrap();
    let leaf = tree.new_leaf_with_context(Style::default(), 7).unwrap();
    let b = tree
        .new_with_children(
            Style {
                display: Display::None,
                size: Size {
                    width: length(20.0),
                    height: length(10.0),
                },
                padding: Rect {
                    left: length(5.0),
                    right: length(5.0),
                    top: length(5.0),
                    bottom: length(5.0),
                },
                ..Default::default()
            },
            &[leaf],
        )
        .unwrap();
    let c = tree.new_leaf(fixed(30.0)).unwrap();
    let row = tree
        .new_with_children(
            Style {
                flex_direction: FlexDirection::Row,
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
                },
                padding: Rect {
                    left: length(4.0),
                    right: length(4.0),
                    top: length(4.0),
                    bottom: length(4.0),
                },
                ..Default::default()
            },
            &[a, b, c],
        )
        .unwrap();
    let mut measured = 0;
    tree.compute_layout_with_measure(row, Size::MAX_CONTENT, |inputs, _, context, style| {
        measured += usize::from(context.is_some());
        taffy::compute_leaf_layout(inputs, style, |_, _| 0.0, |_, _| Size::ZERO)
    })
    .unwrap();
    assert_eq!(measured, 0);
    let c_layout = tree.layout(c).unwrap();
    assert_eq!((c_layout.location.x, c_layout.location.y), (22.0, 4.0));
    assert_eq!(
        tree.layout(row).unwrap().size.width,
        4.0 + 10.0 + 8.0 + 30.0 + 4.0
    );
    for hidden in [b, leaf] {
        let l = tree.layout(hidden).unwrap();
        let geometry = [l.location.x, l.location.y, l.size.width, l.size.height];
        assert_eq!(geometry, [0.0; 4]);
    }
}

/// A hidden 20x10 frame with a padded row rule, so a child would sit inside it.
fn hidden_frame(id: &str, parent: &str) -> Value {
    node(
        id,
        parent,
        "frame",
        json!({"width":20,"height":10,"visible":false,"layout":{"mode":"row","padding":3}}),
    )
}

fn hidden_rect(id: &str, parent: &str, w: f32, h: f32) -> Value {
    node(
        id,
        parent,
        "rectangle",
        json!({"width":w,"height":h,"visible":false}),
    )
}

/// A free root holding a hug row `r` at (40, 30) with `gap:8` and `padding:4`.
fn row(children: Value) -> Value {
    let mut nodes = vec![node(
        "r",
        "f",
        "frame",
        json!({"x":40,"y":30,"width":"hug","height":"hug",
            "layout":{"mode":"row","gap":8,"padding":4}}),
    )];
    nodes.extend(children.as_array().unwrap().iter().cloned());
    input((400., 300.), json!({"mode":"free"}), Value::Array(nodes))
}

#[test]
fn a_hidden_row_child_lays_out_as_if_absent() {
    let with = run(row(json!([
        rect("a", "r", 10., 10.),
        hidden_frame("b", "r"),
        rect("b1", "b", 5., 5.),
        rect("c", "r", 30., 10.)
    ])));
    let without = run(row(json!([
        rect("a", "r", 10., 10.),
        rect("c", "r", 30., 10.)
    ])));
    assert_eq!(with["c"], [40. + 4. + 10. + 8., 34., 30., 10.]);
    assert_eq!(with["c"], without["c"]);
    assert_eq!(with["r"], without["r"]);
    assert_eq!(with["r"], [40., 30., 56., 18.]);
    // Zero size at the parent's origin, and the subtree with it.
    assert_eq!(with["b"], [40., 30., 0., 0.]);
    assert_eq!(with["b1"], [40., 30., 0., 0.]);
}

#[test]
fn the_hidden_flag_marks_the_subtree_and_is_omitted_otherwise() {
    let scene = scene(row(json!([
        rect("a", "r", 10., 10.),
        hidden_frame("b", "r"),
        rect("b1", "b", 5., 5.)
    ])));
    let flags: Vec<_> = scene
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.hidden))
        .collect();
    assert_eq!(
        flags,
        [
            ("f", false),
            ("r", false),
            ("a", false),
            ("b", true),
            ("b1", true)
        ]
    );
    let json = serde_json::to_value(&scene).unwrap();
    assert_eq!(json["nodes"][2].get("hidden"), None);
    assert_eq!(json["nodes"][3]["hidden"], true);
}

#[test]
fn hidden_children_leave_space_between_grow_and_wrap() {
    let spread = |hidden: bool| {
        let mut b = rect("b", "f", 20., 10.);
        if hidden {
            b = hidden_rect("b", "f", 20., 10.);
        }
        run(input(
            (200., 100.),
            json!({"mode":"row","justify":"space-between"}),
            json!([rect("a", "f", 10., 10.), b, rect("c", "f", 30., 10.)]),
        ))
    };
    assert_eq!(spread(true)["c"], [170., 0., 30., 10.]);
    assert_eq!(spread(false)["b"][0], 80.);
    let grow = run(input(
        (200., 100.),
        json!({"mode":"row","gap":10}),
        json!([
            rect("a", "f", 50., 10.),
            hidden_rect("b", "f", 20., 10.),
            node("g", "f", "rectangle", json!({"width":"fill","height":10}))
        ]),
    ));
    assert_eq!(grow["g"], [60., 0., 140., 10.]);
    let wrap = run(input(
        (100., 100.),
        json!({"mode":"row","gap":10,"wrap":true}),
        json!([
            rect("a", "f", 40., 10.),
            hidden_rect("b", "f", 40., 10.),
            rect("c", "f", 40., 10.)
        ]),
    ));
    assert_eq!(wrap["c"], [50., 0., 40., 10.]);
}

#[test]
fn hug_parents_and_a_hug_root_shrink_around_hidden_children() {
    let mut value = input(
        (300., 900.),
        json!({"mode":"column","gap":8,"padding":10}),
        json!([
            rect("a", "f", 100., 40.),
            hidden_rect("b", "f", 100., 200.),
            rect("c", "f", 100., 20.)
        ]),
    );
    value["nodes"][0]["props"]["height"] = json!("hug");
    let scene = scene(value);
    assert_eq!(scene.provenance.viewport.height, 10. + 40. + 8. + 20. + 10.);
    let c = &scene.nodes.iter().find(|n| n.id == "c").unwrap().bounds;
    assert_eq!((c.x, c.y), (10., 58.));
}

#[test]
fn a_hidden_free_child_sits_at_the_parent_origin_and_breakpoints_keep_it_hidden() {
    let nodes = json!([
        node(
            "p",
            "f",
            "frame",
            json!({"x":40,"y":30,"width":100,"height":80})
        ),
        node(
            "k",
            "p",
            "rectangle",
            json!({"x":12,"y":14,"width":20,"height":20,"visible":false})
        ),
        rect("a", "f", 10., 10.)
    ]);
    let b = run(input((400., 300.), json!({"mode":"free"}), nodes.clone()));
    assert_eq!(b["k"], [40., 30., 0., 0.]);
    let responsive = json!({"mode":"free","breakpoints":[
        {"maxWidth":500,"layout":{"mode":"column","gap":8}}
    ]});
    let b = run(input((400., 300.), responsive, nodes));
    assert_eq!(b["p"], [0., 0., 100., 80.]);
    assert_eq!(b["k"], [0., 0., 0., 0.]);
    assert_eq!(b["a"], [0., 88., 10., 10.]);
}

#[test]
fn hidden_text_is_never_measured_and_has_no_lines_or_diagnostics() {
    let value = input(
        (300., 200.),
        json!({"mode":"column"}),
        json!([node(
            "t",
            "f",
            "text",
            json!({"text":"Hidden label","visible":false,"textDecoration":"underline",
                "width":10,"textWrap":"nowrap"})
        )]),
    );
    let input: LayoutInput = serde_json::from_value(value).unwrap();
    let LayoutStep::Ready { scene } = compute(&input, &MeasureCache::new()).unwrap() else {
        panic!("hidden text must not ask for a measurement")
    };
    let t = &scene.nodes[1];
    assert!(t.hidden && t.lines.is_empty() && t.decoration.is_none());
    assert_eq!([t.bounds.width, t.bounds.height], [0., 0.]);
    assert!(scene.diagnostics.is_empty());
}

#[test]
fn a_hidden_scene_root_keeps_its_viewport_box() {
    let mut value = input(
        (320., 200.),
        json!({"mode":"column"}),
        json!([rect("a", "f", 10., 10.)]),
    );
    value["nodes"][0]["props"]["visible"] = json!(false);
    let scene = scene(value);
    let root = &scene.nodes[0];
    assert!(!root.hidden);
    assert_eq!([root.bounds.width, root.bounds.height], [320., 200.]);
    assert!(!scene.nodes[1].hidden);
    assert_eq!(scene.nodes[1].bounds.width, 10.);
}
