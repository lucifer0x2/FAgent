//! Several strokes on one node (`stroke` then `extraStrokes`): each sits at the node edge
//! by its own align and paints over the earlier ones, checked pixel by pixel.
use crate::tests::{node, px, render, scene};
use crate::{EncodeOptions, Prepared};
use serde_json::{json, Value};

fn solid(color: &str, width: f32, align: &str) -> Value {
    json!({"color": [color, color, color, color], "width": [width, width, width, width],
           "align": align})
}

/// One 20 × 20 frame at (4, 4) on a 28 × 28 canvas with `stroke` and `extra` strokes.
fn draw(stroke: Value, extra: Vec<Value>, opacity: f32) -> (Vec<u8>, u16, crate::EncodeStats) {
    let s = scene(
        vec![node(
            "box",
            None,
            "frame",
            [4.0, 4.0, 20.0, 20.0],
            json!({"stroke": stroke, "extraStrokes": extra, "opacity": opacity}),
        )],
        28.0,
        28.0,
    );
    render(&s, EncodeOptions::default())
}

#[test]
fn an_inside_border_and_an_outside_ring_both_paint() {
    let (data, w, _) = draw(
        solid("#000000", 1.0, "inside"),
        vec![solid("#ff0000", 2.0, "outside")],
        1.0,
    );
    for (x, want) in [
        (1, [0, 0, 0, 0]),
        (2, [255, 0, 0, 255]),
        (3, [255, 0, 0, 255]),
        (4, [0, 0, 0, 255]),
        (5, [0, 0, 0, 0]),
    ] {
        assert_eq!(px(&data, w, x, 14), want, "x={x}");
    }
}

#[test]
fn a_later_stroke_covers_an_earlier_one_where_they_overlap() {
    let (data, w, _) = draw(
        solid("#000000", 4.0, "inside"),
        vec![solid("#ff0000", 2.0, "inside")],
        1.0,
    );
    for x in [4, 5] {
        assert_eq!(px(&data, w, x, 14), [255, 0, 0, 255], "top entry at x={x}");
    }
    for x in [6, 7] {
        assert_eq!(px(&data, w, x, 14), [0, 0, 0, 255], "bottom entry at x={x}");
    }
}

#[test]
fn an_extra_stroke_can_be_dashed() {
    let mut dashed = solid("#ff0000", 2.0, "outside");
    dashed["dash"] = json!([4, 4]);
    let (data, w, _) = draw(solid("#000000", 1.0, "inside"), vec![dashed], 1.0);
    let row: Vec<u8> = (4..24).map(|x| px(&data, w, x, 2)[3]).collect();
    assert!(row.contains(&255) && row.contains(&0), "{row:?}");
    assert_eq!(
        px(&data, w, 4, 14),
        [0, 0, 0, 255],
        "the solid border stays"
    );
}

#[test]
fn group_opacity_composites_overlapping_strokes_once() {
    let (data, w, stats) = draw(
        solid("#000000", 4.0, "inside"),
        vec![solid("#000000", 2.0, "inside")],
        0.5,
    );
    assert_eq!(stats.layers, 1, "one opacity layer");
    let a = px(&data, w, 4, 14)[3];
    assert!((i32::from(a) - 128).abs() <= 1, "overlap alpha {a}");
    assert_eq!(px(&data, w, 6, 14)[3], a);
}

#[test]
fn culling_and_stand_ins_cover_every_stroke() {
    let nodes = |extra: Vec<Value>, height: f32| {
        let n = node(
            "bar",
            None,
            "frame",
            [10.0, 10.0, 40.0, height],
            json!({"stroke": solid("#000000", 1.0, "inside"), "extraStrokes": extra}),
        );
        scene(vec![n], 64.0, 64.0).nodes
    };
    let ring = vec![solid("#ff0000", 6.0, "outside")];
    let extent = Prepared::from_nodes(&nodes(ring.clone(), 20.0))
        .extent()
        .unwrap();
    assert_eq!(
        (extent.x0, extent.y0),
        (3.0, 3.0),
        "6 px ring + 1 px margin"
    );
    // A zero-height divider paints only its outside extra: the stand-in is that ring.
    let p = Prepared::from_nodes(&nodes(ring, 0.0));
    assert_eq!(p.lod.rect(0), [4.0, 4.0, 56.0, 16.0]);
    assert!(
        p.lod.premul(0)[0] > 0.0,
        "the stand-in takes the ring color"
    );
}

#[test]
fn inset_shadows_sit_inside_the_widest_inside_stroke() {
    let shadow =
        json!([{"x": 0, "y": 0, "blur": 0, "spread": 2, "color": "#000000", "inset": true}]);
    let s = scene(
        vec![node(
            "box",
            None,
            "frame",
            [4.0, 4.0, 20.0, 20.0],
            json!({"fill": "#ffffff", "shadow": shadow,
                   "stroke": solid("#00000000", 1.0, "inside"),
                   "extraStrokes": [solid("#00000000", 4.0, "inside")]}),
        )],
        28.0,
        28.0,
    );
    let (data, w, _) = render(&s, EncodeOptions::default());
    assert_eq!(
        px(&data, w, 6, 14),
        [255, 255, 255, 255],
        "inside the 4 px stroke"
    );
    assert_eq!(
        px(&data, w, 8, 14),
        [0, 0, 0, 255],
        "shadow at the padding edge"
    );
}
