use super::{super::measure, *};
use crate::tab::{
    fixture::{self, node},
    Tab,
};
use egui::{emath::GuiRounding, vec2, Rangef};
use serde_json::json;

const A: [f64; 4] = [100.0, 100.0, 80.0, 40.0];
const LABEL: Vec2 = vec2(30.0, 16.0);
const BADGE: Vec2 = vec2(70.0, 18.0);

/// The axis, the length, where the line is on the other axis, and the end of an edge that is
/// short.
fn told(a: [f64; 4], b: [f64; 4]) -> Vec<(Axis, f64, f64, Option<f64>)> {
    let spans = spans(a, b).into_iter();
    let drawn = spans.filter(|span| measure::distance(span.length()).is_some());
    let near = |at: f64| (at * 1000.0).round() / 1000.0;
    drawn
        .map(|span| {
            (
                span.axis,
                near(span.length()),
                near(span.across),
                span.short,
            )
        })
        .collect()
}

#[test]
fn one_in_the_other_has_the_distances_of_all_four_edges() {
    let around = [60.0, 90.0, 200.0, 150.0];
    let expected = [
        (Axis::X, 40.0, 120.0, None),
        (Axis::X, 80.0, 120.0, None),
        (Axis::Y, 10.0, 140.0, None),
        (Axis::Y, 100.0, 140.0, None),
    ];
    // Whichever of them is selected, through the middle of the inner one.
    assert_eq!(told(A, around), expected);
    assert_eq!(told(around, A), expected);
    // At an edge there is no distance, and a computed size is a little off.
    let at_the_corner = [100.0, 100.0 + 1e-5, 200.0, 40.0];
    assert_eq!(told(A, at_the_corner), [(Axis::X, 120.0, 120.0, None)]);
    assert!(told(A, A).is_empty());
    // A line as thin as nothing is in it all the same.
    let thin = [100.0, 130.0, 80.0, 0.0];
    let expected = [(Axis::Y, 30.0, 140.0, None), (Axis::Y, 10.0, 140.0, None)];
    assert_eq!(told(thin, A), expected);
}

#[test]
fn boxes_that_face_each_other_have_one_distance() {
    let right = [212.5, 120.0, 50.0, 300.0];
    // In the middle of what both have in common, from 120 to 140.
    assert_eq!(told(A, right), [(Axis::X, 32.5, 130.0, None)]);
    assert_eq!(told(right, A), [(Axis::X, 32.5, 130.0, None)]);
    let above = [90.0, 20.0, 40.0, 60.0];
    assert_eq!(told(A, above), [(Axis::Y, 20.0, 115.0, None)]);
    assert_eq!(told(above, A), [(Axis::Y, 20.0, 115.0, None)]);
}

#[test]
fn boxes_apart_on_both_axes_have_two_and_an_edge_is_prolonged() {
    // From the middles of the edges of the selected one to the edges of the other.
    let below = [240.0, 200.0, 30.0, 20.0];
    let expected = [
        (Axis::X, 60.0, 120.0, Some(200.0)),
        (Axis::Y, 60.0, 140.0, Some(240.0)),
    ];
    assert_eq!(told(A, below), expected);
    let expected = [
        (Axis::X, 60.0, 210.0, Some(140.0)),
        (Axis::Y, 60.0, 255.0, Some(180.0)),
    ];
    assert_eq!(told(below, A), expected);
}

#[test]
fn boxes_that_touch_have_no_distance_there() {
    let beside = [180.0, 110.0, 40.0, 40.0];
    assert!(told(A, beside).is_empty() && told(beside, A).is_empty());
    // In a corner only, and nearly.
    assert!(told(A, [180.0, 140.0, 40.0, 40.0]).is_empty());
    assert!(told(A, [180.0 - 1e-4, 110.0, 40.0, 40.0]).is_empty());
    // Side by side, one farther down.
    let lower = [180.0, 170.0, 40.0, 40.0];
    let expected = [(Axis::Y, 30.0, 140.0, Some(180.0))];
    assert_eq!(told(A, lower), expected);
}

#[test]
fn boxes_that_overlap_have_the_distances_of_equal_edges() {
    let over = [150.0, 120.0, 100.0, 100.0];
    let expected = [
        (Axis::X, 50.0, 130.0, None),
        (Axis::X, 70.0, 130.0, None),
        (Axis::Y, 20.0, 165.0, None),
        (Axis::Y, 80.0, 165.0, None),
    ];
    assert_eq!(told(A, over), expected);
    // With an edge in common, and as a cross.
    let expected = [(Axis::X, 50.0, 120.0, None), (Axis::X, 50.0, 120.0, None)];
    assert_eq!(told(A, [150.0, 100.0, 80.0, 40.0]), expected);
    let cross = told(A, [120.0, 50.0, 20.0, 200.0]);
    let lengths: Vec<f64> = cross.iter().map(|(_, length, ..)| *length).collect();
    assert_eq!(lengths, [20.0, 40.0, 50.0, 110.0]);
}

/// The boxes on the board of a tab, scene px.
fn boxes<const N: usize>(tab: &Tab, ids: [&str; N]) -> [[f64; 4]; N] {
    ids.map(|id| tab.shape(id).unwrap().rect)
}

#[test]
fn a_node_that_sticks_out_and_a_virtual_child_are_measured_as_others() {
    let paint = "#112233";
    let mut tab = fixture::tab(json!([
        node("home", None, "page", json!({})),
        node(
            "screen",
            Some("home"),
            "frame",
            json!({"width":390,"height":600})
        ),
        node(
            "out",
            Some("screen"),
            "rectangle",
            json!({"x":-24,"y":-30,"width":100,"height":60,"fill":paint})
        ),
        node(
            "use",
            Some("screen"),
            "instance",
            json!({"componentId":"part","x":40,"y":120.5})
        ),
        node("parts", None, "page", json!({})),
        node(
            "part",
            Some("parts"),
            "frame",
            json!({"component":{"name":"Part"},"width":200,"height":100})
        ),
        node(
            "dot",
            Some("part"),
            "rectangle",
            json!({"x":16,"y":8.5,"width":24,"height":20,"fill":paint})
        ),
    ]));
    fixture::load(&mut tab);
    let texts = |a: &str, b: &str| {
        let [a, b] = boxes(&tab, [a, b]);
        let spans = spans(a, b).into_iter();
        let texts = spans.filter_map(|span| measure::distance(span.length()));
        texts.collect::<Vec<_>>()
    };
    // It overlaps its frame: 390 − 76 to the right, 600 − 30 down.
    assert_eq!(texts("out", "screen"), ["24", "314", "30", "570"]);
    // `dot` is at 56, 129 in the frame, under what sticks out.
    assert_eq!(texts("use/dot", "out"), ["99"]);
    assert_eq!(texts("use/dot", "use"), ["16", "160", "8.5", "71.5"]);
}

#[test]
fn lines_are_on_the_edges_and_a_dashed_one_leads_to_their_end() {
    let below = [240.0, 200.0, 30.0, 20.0];
    // At twice the size.
    let at = |x: f64, y: f64| pos2(x as f32 * 2.0, y as f32 * 2.0);
    let spans = spans(A, below);
    let (line, edge) = spans[0].lines(at);
    assert_eq!(line.rect(2.0), rect(360.0, 239.5, 120.0, 1.0));
    // Up from the corner of the other box.
    assert_eq!(edge.unwrap().rect(2.0), rect(479.5, 240.0, 1.0, 160.0));
    assert_eq!((edge.unwrap().from, edge.unwrap().to), (400.0, 240.0));
    let (line, edge) = spans[1].lines(at);
    assert_eq!(line.rect(2.0), rect(279.5, 280.0, 1.0, 120.0));
    assert_eq!(edge.unwrap().rect(2.0), rect(280.0, 399.5, 200.0, 1.0));
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(width, height))
}

fn room() -> Room {
    Room {
        areas: vec![rect(94.0, 44.0, 812.0, 612.0)],
        names: Vec::new(),
        labels: Vec::new(),
        lines: Vec::new(),
        pixels_per_point: 2.0,
    }
}

/// The labels of the lines between two boxes of the window, and the badge of the first.
fn placed(a: Rect, b: Rect, room: &mut Room) -> (Vec<Rect>, Option<Rect>) {
    let sides = |of: Rect| [of.left(), of.top(), of.width(), of.height()].map(f64::from);
    let at = |x: f64, y: f64| pos2(x as f32, y as f32).round_to_pixels(2.0);
    let spans = spans(sides(a), sides(b)).into_iter();
    let spans = spans.filter(|span| measure::distance(span.length()).is_some());
    let lines: Vec<Segment> = spans.map(|span| span.lines(at).0).collect();
    room.lines = lines.iter().map(|line| line.rect(2.0)).collect();
    for line in &lines {
        if let Some(label) = label(line, LABEL, room) {
            assert!(room.is_free(label), "{label:?}: {a:?} {b:?}");
            room.labels.push(label);
        }
    }
    (room.labels.clone(), measure::badge(a, BADGE, room))
}

#[test]
fn a_label_is_on_its_line_or_beside_one_that_is_too_short() {
    let (a, b) = (
        rect(200.0, 200.0, 100.0, 60.0),
        rect(400.0, 200.0, 50.0, 60.0),
    );
    let (labels, badge) = placed(a, b, &mut room());
    assert_eq!(labels, [rect(335.0, 222.0, 30.0, 16.0)]);
    assert_eq!(badge.unwrap().min, pos2(215.0, 266.0), "under it as always");
    // Under a level one.
    let (labels, _) = placed(a, b.translate(vec2(-92.0, 0.0)), &mut room());
    assert_eq!(labels, [rect(289.0, 233.0, 30.0, 16.0)]);
    // Right of an upright one, which begins where the badge would be.
    let below = rect(200.0, 280.0, 100.0, 60.0);
    let (labels, badge) = placed(a, below, &mut room());
    assert_eq!(labels, [rect(253.0, 262.0, 30.0, 16.0)]);
    assert_eq!(badge.unwrap(), rect(176.5, 266.0, 70.0, 18.0));
}

#[test]
fn labels_and_the_badge_keep_off_each_other_the_names_and_the_lines_everywhere() {
    let sizes = [4.0, 24.0, 70.0, 200.0];
    let sizes = sizes.map(|width| sizes.map(|height| vec2(width, height)));
    let sizes: Vec<Vec2> = sizes.into_iter().flatten().collect();
    let ways = [-150.0, -40.0, -12.0, 0.0, 9.0, 30.0, 120.0];
    let middles = [pos2(500.0, 350.0), pos2(104.0, 640.0), pos2(890.0, 60.0)];
    let mut count = 0;
    for middle in middles {
        let name = Rect::from_center_size(middle + vec2(20.0, -44.0), vec2(90.0, 19.0));
        for (a, b) in sizes
            .iter()
            .flat_map(|a| sizes.iter().map(move |b| (*a, *b)))
        {
            for (x, y) in ways.iter().flat_map(|x| ways.map(|y| (*x, y))) {
                let a = Rect::from_center_size(middle, a).round_to_pixels(2.0);
                let b = Rect::from_center_size(middle + vec2(x, y), b).round_to_pixels(2.0);
                let mut room = room();
                room.names.push(name);
                let (labels, badge) = placed(a, b, &mut room);
                let area = room.areas[0].expand(0.1);
                assert!(labels.iter().all(|label| area.contains_rect(*label)));
                let Some(badge) = badge else {
                    continue;
                };
                count += 1;
                assert!(room.is_free(badge), "{badge:?}: {a:?} {b:?}");
                assert!(room.spares_lines(badge), "{badge:?}: {a:?} {b:?}");
            }
        }
    }
    assert!(count > 10_000, "{count}");
}

#[test]
fn a_line_that_leaves_the_board_has_its_label_where_it_is_seen() {
    let a = rect(200.0, 200.0, 100.0, 60.0);
    let (labels, _) = placed(a, rect(5000.0, 200.0, 100.0, 60.0), &mut room());
    // From 300 to the end of the free board, which is 900 without its margin.
    assert_eq!(labels[0].x_range(), Rangef::new(585.0, 615.0));
}

#[test]
fn a_label_beside_its_line_leaves_the_others_to_be_seen() {
    // Four points wide, ten away from the right edge: a label under that line would lie over the
    // one that goes down from the middle.
    let inner = rect(300.0, 300.0, 4.0, 4.0);
    let mut room = room();
    let (labels, _) = placed(inner, rect(200.0, 200.0, 114.0, 300.0), &mut room);
    assert_eq!(labels.len(), 4);
    let down = Rect::from_min_max(pos2(301.5, 304.0), pos2(302.5, 390.0));
    assert!(!down.intersects(labels[1]), "{labels:?}");
    assert_eq!(labels[1].min, pos2(307.0, 305.0));
}

#[test]
fn a_line_without_a_height_overlaps_what_it_crosses() {
    let around = [100.0, 200.0, 100.0, 100.0];
    let line = |height: f64| [80.0, 250.0, 140.0, height];
    let lengths = |a, b| {
        let mut lengths: Vec<f64> = told(a, b).iter().map(|(_, length, ..)| *length).collect();
        lengths.sort_by(f64::total_cmp);
        lengths
    };
    // As one with a height does.
    assert_eq!(lengths(line(1.0), around), [20.0, 20.0, 49.0, 50.0]);
    let expected = [
        (Axis::X, 20.0, 250.0, None),
        (Axis::X, 20.0, 250.0, None),
        (Axis::Y, 50.0, 150.0, None),
        (Axis::Y, 50.0, 150.0, None),
    ];
    assert_eq!(told(line(0.0), around), expected);
    assert_eq!(told(around, line(0.0)), expected);
    // Upright, and two of them on each other.
    let upright = [150.0, 180.0, 0.0, 140.0];
    assert_eq!(lengths(upright, around), [20.0, 20.0, 50.0, 50.0]);
    let next = [100.0, 250.0, 300.0, 0.0];
    assert_eq!(lengths(line(0.0), next), [20.0, 180.0]);
    // Below the box it faces that, and at its edge it touches it.
    let below = [150.0, 330.0, 0.0, 40.0];
    assert_eq!(told(below, around), [(Axis::Y, 30.0, 150.0, None)]);
    let edge = [80.0, 200.0, 140.0, 0.0];
    assert!(told(edge, around).is_empty() && told(around, edge).is_empty());
}
