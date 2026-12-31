//! The rule a stack is told to have is the one its scene was computed with, whatever changed it.
use super::*;
use fagent_layout::Stack;
use fagent_scene_wasm::read_scope::ReadView;
use fagent_scene_wasm::Snapshot;
use std::sync::Arc;

const WIDTH: f64 = 390.0;

fn node(id: &str, parent: &str, kind: &str, props: Value) -> Value {
    json!({"id":id,"parentId":parent,"sortKey":0,"kind":kind,"props":props})
}

/// A stack of two boxes with this `layout`, 20 and 30 px wide.
fn stack(id: &str, parent: &str, more: Value) -> Vec<Value> {
    let mut props = json!({"width":200,"height":120});
    let more = more.as_object().unwrap().clone();
    props.as_object_mut().unwrap().extend(more);
    let part = |name: &str, width: u32| {
        let look = json!({"width":width,"height":10,"fill":"#112233"});
        node(&format!("{id}-{name}"), id, "rectangle", look)
    };
    vec![
        node(id, parent, "frame", props),
        part("1", 20),
        part("2", 30),
    ]
}

fn project(revision: u64) -> Value {
    let mut project = snapshot(revision, "");
    project["tokens"] = json!([{"id":"room","name":"Room","type":"dimension",
        "value":{"default":16,"themes":{"dense":6}}}]);
    let room = json!({"tokenId":"room"});
    let mut nodes = vec![
        json!({"id":"page","parentId":null,"sortKey":0,"kind":"page","props":{}}),
        node(
            "frame",
            "page",
            "frame",
            json!({"width":WIDTH,"height":600}),
        ),
        node(
            "dense",
            "frame",
            "frame",
            json!({"theme":"dense","width":300,"height":300}),
        ),
        json!({"id":"parts","parentId":null,"sortKey":1,"kind":"page","props":{}}),
        node(
            "use",
            "frame",
            "instance",
            json!({"componentId":"part","layout":{"gap":5},
                "overrides":{"part-inner":{"layout":{"padding":[1,2,3,4]}}}}),
        ),
    ];
    nodes.extend(stack(
        "plain",
        "frame",
        json!({"layout":{"mode":"row","padding":[4,8],"gap":3}}),
    ));
    nodes.extend(stack(
        "narrow",
        "frame",
        json!({"layout":{"mode":"row","padding":30,"gap":20,"breakpoints":[
            {"maxWidth":400,"layout":{"mode":"column","padding":[7,8,9,10],"gap":11}}]},
            "responsive":[{"maxWidth":400,"props":{"width":180}}]}),
    ));
    nodes.extend(stack(
        "token",
        "dense",
        json!({"layout":{"mode":"column","padding":[room, 12],"gap":room}}),
    ));
    nodes.extend(stack(
        "border",
        "frame",
        json!({"layout":{"mode":"column","padding":6,"gap":2},
            "stroke":{"color":"#000000","width":[1,2,3,4]}}),
    ));
    nodes.extend(stack(
        "outline",
        "frame",
        json!({"layout":{"mode":"column","padding":6},
            "stroke":{"color":"#000000","width":4,"align":"outside"}}),
    ));
    nodes.extend(stack("free", "frame", json!({"layout":{"mode":"free"}})));
    nodes.extend(stack(
        "part",
        "parts",
        json!({"component":{"name":"Part"},"layout":{"mode":"column","padding":9,"gap":4}}),
    ));
    nodes.extend(stack(
        "part-inner",
        "part",
        json!({"layout":{"mode":"row","padding":20,"gap":6}}),
    ));
    project["nodes"] = json!(nodes);
    project
}

fn shown(revision: u64) -> Model {
    let mut model = Model::new();
    load(&mut model, revision);
    model.set_layout(vec![place("frame", 0.0)]);
    model.compute(revision, "frame", WIDTH, 600.0, "d").unwrap();
    assert!(model.commit("frame"));
    model.forget_resolved("frame");
    model
}

fn load(model: &mut Model, revision: u64) {
    let snapshot: Snapshot = serde_json::from_value(project(revision)).unwrap();
    model.load_view(Arc::new(ReadView::new(snapshot)));
}

/// `[x, y, width, height]` in the frame.
fn bounds(model: &Model, id: &str) -> [f32; 4] {
    let b = model.bounds("frame", None, &[id.to_owned()]).pop().unwrap();
    [b.x, b.y, b.width, b.height]
}

#[test]
fn the_children_of_a_stack_are_where_its_rule_has_them() {
    let model = shown(1);
    let none = [0.0; 4];
    for (id, is_row, padding, insets, gap) in [
        ("plain", true, [4., 8., 4., 8.], none, 3.),
        // Its breakpoint is another way to lay out as well.
        ("narrow", false, [7., 8., 9., 10.], none, 11.),
        // With the value of the theme around it.
        ("token", false, [6., 12., 6., 12.], none, 6.),
        ("border", false, [6.; 4], [1., 2., 3., 4.], 2.),
        // The instance changes the gap of the component, and the padding of a node in it.
        ("use", false, [9.; 4], none, 5.),
        ("use/part-inner", true, [1., 2., 3., 4.], none, 6.),
    ] {
        let part = |name: &str| match id {
            "use" => format!("use/part-{name}"),
            _ => format!("{id}-{name}"),
        };
        let expected = Stack {
            is_row,
            wrap: false,
            gap,
            padding,
            insets,
        };
        assert_eq!(model.stack("frame", id), Some(expected), "{id}");
        let [x, y, ..] = bounds(&model, id);
        let [first_x, first_y, width, height] = bounds(&model, &part("1"));
        let start = [padding[0] + insets[0], padding[3] + insets[3]];
        assert_eq!([first_y - y, first_x - x], start, "{id}");
        let [second_x, second_y, ..] = bounds(&model, &part("2"));
        let between = match is_row {
            true => second_x - first_x - width,
            false => second_y - first_y - height,
        };
        assert_eq!(between, gap, "{id}");
    }
    let outline = model.stack("frame", "outline").unwrap();
    assert_eq!(outline.insets, [0.0; 4], "it is around the box");
    assert_eq!(model.resolved_frames(), 0, "nothing is kept");
}

#[test]
fn what_is_no_stack_or_is_behind_has_no_rule() {
    let mut model = shown(1);
    for id in ["frame", "free", "dense", "plain-1", "gone", "page"] {
        assert_eq!(model.stack("frame", id), None, "{id}");
    }
    assert_eq!(model.stack("gone", "plain"), None);
    // The frame still shows the first revision, whose rule may have been another one.
    load(&mut model, 2);
    assert_eq!(model.stack("frame", "plain"), None);
    assert!(model.reuse("frame", "d", 2));
    assert!(model.stack("frame", "plain").is_some());
}

#[test]
fn everything_under_a_point_is_found_from_the_top_down() {
    let model = shown(1);
    let frame = model.frame("frame").unwrap();
    let hits = |x: f64, y: f64| frame.hits(x, y).collect::<Vec<_>>();
    // `use`, `plain` and the others are all in the corner of the frame, one over the other.
    let all = hits(12.0, 12.0);
    assert_eq!(all.first(), frame.hit_test(12.0, 12.0).as_ref());
    assert_eq!(all.last(), Some(&"frame"));
    let order = |id: &str| all.iter().position(|hit| *hit == id);
    assert!(order("use/part-1") < order("use"), "{all:?}");
    assert!(order("plain-1") < order("plain"), "{all:?}");
    assert!(hits(-3.0, 12.0).is_empty() && hits(12.0, 603.0).is_empty());
    assert_eq!(hits(0.0, 600.0), ["frame"], "its edge is in it");
}
