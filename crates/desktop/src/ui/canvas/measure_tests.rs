use super::*;
use crate::tab::{
    fixture::{self, node},
    Tab,
};
use egui::{emath::GuiRounding, vec2, Rangef};
use serde_json::json;

const LABEL: Vec2 = vec2(30.0, 16.0);
const BADGE: Vec2 = vec2(70.0, 18.0);

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(width, height))
}

/// A free board that takes labels in 800 × 600 at (100, 50).
fn room() -> Room {
    Room {
        areas: vec![rect(100.0, 50.0, 800.0, 600.0).expand(MARGIN)],
        names: Vec::new(),
        labels: Vec::new(),
        lines: Vec::new(),
        pixels_per_point: 2.0,
    }
}

/// Both labels and the badge, as they go together. A line of which nothing is seen has no label.
fn placed(node: Rect, frame: Rect, room: &Room) -> [Option<Rect>; 3] {
    let mut room = Room {
        areas: room.areas.clone(),
        names: room.names.clone(),
        labels: Vec::new(),
        lines: Vec::new(),
        pixels_per_point: room.pixels_per_point,
    };
    let [up, left] = [Line::up(node, frame), Line::left(node, frame)].map(|line| {
        let label = line.label(LABEL, &room);
        let is_seen = room.areas.iter().any(|area| line.run.seen(*area).is_some());
        assert_eq!(label.is_some(), is_seen, "{node:?} in {frame:?}");
        if let Some(label) = label {
            let is_clear = room.is_free(label) && line.spares_node(label);
            assert!(is_clear, "{label:?}: {node:?} in {frame:?}");
            room.labels.push(label);
        }
        label
    });
    let badge = badge(node, BADGE, &room);
    let is_free = badge.is_none_or(|badge| room.is_free(badge));
    assert!(is_free, "{badge:?}: {node:?} in {frame:?}");
    [up, left, badge]
}

/// [`placed`] where there is room for all.
fn marks(node: Rect, frame: Rect, room: &Room) -> [Rect; 3] {
    placed(node, frame, room).map(Option::unwrap)
}

/// The ends of a line, from the first dash at the node to the last one.
fn drawn(line: Line) -> Rect {
    let dashes = line.run.dashes(Rect::EVERYTHING, 2.0);
    dashes.into_iter().reduce(Rect::union).unwrap()
}

#[test]
fn a_node_inside_its_frame() {
    let (node, frame) = (
        rect(300.0, 250.0, 101.0, 60.0),
        rect(200.0, 100.0, 390.0, 500.0),
    );
    let (up, left) = (Line::up(node, frame), Line::left(node, frame));
    // From the middle of the node's edges to those of the frame, one point thick.
    let (up_drawn, left_drawn) = (drawn(up), drawn(left));
    assert_eq!(up_drawn.x_range(), Rangef::new(350.0, 351.0));
    assert_eq!((up_drawn.top(), up_drawn.bottom()), (100.0, 250.0));
    assert_eq!(left_drawn.y_range(), Rangef::new(279.5, 280.5));
    assert_eq!((left_drawn.left(), left_drawn.right()), (200.0, 300.0));

    let [up, left, badge] = marks(node, frame, &room());
    assert_eq!(up, rect(335.5, 167.0, 30.0, 16.0), "in the middle");
    assert_eq!(left, rect(235.0, 272.0, 30.0, 16.0));
    assert_eq!(badge, rect(315.5, 316.0, 70.0, 18.0), "centered below");
}

#[test]
fn a_text_for_every_distance_but_the_shortest() {
    assert_eq!(size(139.0, 19.0), "139 × 19");
    assert_eq!(size(66.666_666, 0.5), "66.67 × 0.5");
    assert_eq!(distance(24.126).unwrap(), "24.13");
    // It sticks out.
    assert_eq!(distance(-24.0).unwrap(), "-24");
    assert_eq!(distance(0.5).unwrap(), "0.5");
    // At the edge, or as good as.
    for touching in [0.0, 0.49, -0.49] {
        assert_eq!(distance(touching), None);
    }
}

#[test]
fn a_node_that_sticks_out_has_its_lines_over_itself() {
    let (node, frame) = (
        rect(200.0, 150.0, 200.0, 200.0),
        rect(260.0, 200.0, 400.0, 400.0),
    );
    let (up, left) = (Line::up(node, frame), Line::left(node, frame));
    assert_eq!(drawn(up), rect(299.5, 150.0, 1.0, 50.0));
    assert_eq!(drawn(left), rect(200.0, 249.5, 60.0, 1.0));
    let [up, left, _] = marks(node, frame, &room());
    assert_eq!(up.center(), pos2(300.0, 175.0));
    assert_eq!(left.center(), pos2(230.0, 250.0));
}

#[test]
fn a_line_shorter_than_its_label_has_it_beside_it() {
    let frame = rect(200.0, 100.0, 390.0, 500.0);
    for (x, y) in [(38.0, 24.0), (12.0, 8.0), (0.3, 0.2)] {
        let node = rect(200.0 + x, 100.0 + y, 80.0, 40.0);
        let [up, left, badge] = marks(node, frame, &room());
        let (over, beside) = (Line::up(node, frame), Line::left(node, frame));
        for dash in over.run.dashes(Rect::EVERYTHING, 2.0) {
            assert!(!dash.intersects(up), "{x} {y}");
        }
        for dash in beside.run.dashes(Rect::EVERYTHING, 2.0) {
            assert!(!dash.intersects(left), "{x} {y}");
        }
        // Clear of the outline as well.
        assert!(!node.expand(1.0).intersects(up) && !node.expand(1.0).intersects(left));
        assert_eq!(
            badge.top(),
            (node.bottom() + BADGE_GAP).round_to_pixels(2.0)
        );
    }
    // One that is a little longer has it in its middle.
    let node = rect(240.0, 126.0, 80.0, 40.0);
    let [up, left, _] = marks(node, frame, &room());
    assert_eq!((up.center().y, left.center().x), (113.0, 220.0));
}

#[test]
fn a_label_is_in_the_middle_of_what_is_seen_of_its_line() {
    // The frame begins far above and left of the free board, the node is in it.
    let frame = rect(-1e6, -1e6, 2e6, 2e6);
    let node = rect(500.0, 350.0, 100.0, 50.0);
    let [up, left, _] = marks(node, frame, &room());
    assert_eq!(up.center(), pos2(550.0, 200.0));
    assert_eq!(left.center(), pos2(300.0, 375.0));
    let dashes = Line::up(node, frame)
        .run
        .dashes(rect(0.0, 0.0, 1000.0, 700.0), 2.0);
    assert!((49..=51).contains(&dashes.len()), "{}", dashes.len());
    // A line that passes beside the free board has none.
    let hidden = rect(20.0, 350.0, 40.0, 40.0);
    assert_eq!(Line::up(hidden, frame).label(LABEL, &room()), None);
    // What is seen is short. The label stays in the free board, and off the node's edge.
    let near = rect(105.0, 350.0, 100.0, 50.0);
    let label = Line::left(near, frame).label(LABEL, &room());
    assert_eq!(
        label.unwrap(),
        rect(108.0, 356.0, 30.0, 16.0),
        "in the node"
    );
}

#[test]
fn dashes_keep_their_size_and_move_with_the_node() {
    let frame = rect(200.0, 100.0, 390.0, 500.0);
    let node = |y: f32| rect(300.0, y, 100.0, 60.0);
    for y in [250.0, 251.5, 252.0] {
        let dashes = Line::up(node(y), frame).run.dashes(Rect::EVERYTHING, 2.0);
        assert_eq!(dashes[0], rect(349.5, y - 4.0, 1.0, 4.0));
        assert_eq!(dashes[1], rect(349.5, y - 11.0, 1.0, 4.0));
        for dash in dashes {
            assert_eq!(dash, dash.round_to_pixels(2.0), "on whole pixels");
        }
    }
}

#[test]
fn the_badge_goes_above_and_then_inside_where_the_board_ends() {
    let room = room();
    let badge = |node: Rect| badge(node, BADGE, &room);
    // Near the bottom: 23 points are not enough under it.
    assert_eq!(
        badge(rect(400.0, 500.0, 100.0, 127.0)).unwrap(),
        rect(415.0, 476.0, 70.0, 18.0)
    );
    assert_eq!(
        badge(rect(400.0, 500.0, 100.0, 126.0)).unwrap(),
        rect(415.0, 632.0, 70.0, 18.0)
    );
    // Near the top there is room under it.
    assert_eq!(badge(rect(400.0, 40.0, 100.0, 60.0)).unwrap().top(), 106.0);
    // From one end to the other, and larger than the board.
    for node in [
        rect(400.0, 60.0, 100.0, 580.0),
        rect(-900.0, -900.0, 2800.0, 2900.0),
    ] {
        let badge = badge(node).unwrap();
        assert_eq!(badge.bottom(), node.bottom().min(650.0) - BADGE_GAP);
        assert_eq!(badge.center().x, node.center().x);
    }
    // At a side it moves just as far as it must.
    assert_eq!(badge(rect(80.0, 300.0, 50.0, 50.0)).unwrap().left(), 100.0);
    assert_eq!(
        badge(rect(880.0, 300.0, 50.0, 50.0)).unwrap().right(),
        900.0
    );
    // Behind a card, or out of the window.
    assert_eq!(badge(rect(20.0, 300.0, 50.0, 50.0)), None);
}

/// [`room`] with the zoom controls under it, from 306 on, and a free place left of them.
fn with_controls() -> Room {
    let mut room = room();
    room.areas.push(rect(94.0, 656.0, 212.0, 86.0));
    room
}

#[test]
fn beside_the_zoom_controls_there_is_room_too() {
    let room = with_controls();
    // The bottom bar of a screen, all of it lower than the top of the controls.
    let (node, frame) = (
        rect(150.0, 660.0, 500.0, 30.0),
        rect(150.0, 100.0, 500.0, 620.0),
    );
    let badge = badge(node, BADGE, &room).unwrap();
    assert_eq!((badge.right(), badge.top()), (300.0, 696.0));
    // Most of a line decides where its label goes.
    let up = Line::up(node, frame).label(LABEL, &room).unwrap();
    assert_eq!(up.center(), pos2(400.0, 375.0));
}

#[test]
fn a_root_frame_has_the_badge_alone_and_keeps_its_name() {
    let tab = tab();
    let bounds = bounds(&tab, "screen");
    assert_eq!((distance(bounds[0]), distance(bounds[1])), (None, None));
    assert_eq!(size(bounds[2], bounds[3]), "390 × 600");

    let frame = rect(300.0, 300.0, 97.0, 340.0);
    let mut room = room();
    room.names = vec![rect(300.0, 268.0, 90.0, 19.0)];
    let place = badge(frame, BADGE, &room).unwrap();
    assert_eq!(place.bottom(), 634.0, "inside: its name is above it");
    // The name of a frame in the next row.
    let frame = rect(300.0, 300.0, 97.0, 200.0);
    room.names.push(rect(300.0, 508.0, 90.0, 19.0));
    assert_eq!(badge(frame, BADGE, &room).unwrap().bottom(), 494.0);
}

#[test]
fn a_label_leaves_the_name_of_the_frame_readable() {
    let frame = rect(200.0, 100.0, 390.0, 500.0);
    let mut room = room();
    room.names = vec![rect(200.0, 74.0, 130.0, 19.0)];
    let label = |node: Rect| {
        let label = Line::up(node, frame).label(LABEL, &room).unwrap();
        assert!(!label.intersects(room.names[0]));
        label
    };
    // Its middle is at 255, so it would begin at 258.
    let node = |y: f32, width: f32, height: f32| rect(255.0 - width / 2.0, y, width, height);
    // Lower by a point, then into the node, or next to one that is too small for it.
    assert_eq!(label(node(112.0, 90.0, 40.0)).min, pos2(258.0, 94.0));
    assert_eq!(label(node(102.0, 90.0, 40.0)).min, pos2(258.0, 105.0));
    assert_eq!(label(node(102.0, 90.0, 12.0)).min, pos2(303.0, 94.0));
    assert_eq!(label(node(102.0, 20.0, 40.0)).min, pos2(268.0, 94.0));
    // One that sticks out has the name under it, and the label on its line.
    assert_eq!(label(node(70.0, 90.0, 80.0)).min, pos2(240.0, 94.0));
}

#[test]
fn the_second_label_gives_way_to_the_first() {
    // 24 × 24 at (48, 300) in 390 × 844, at 10 %: both want to be above the node.
    let node = rect(500.0, 330.0, 2.5, 2.5);
    let [up, left, badge] = marks(node, rect(495.0, 300.0, 39.0, 84.5), &room());
    assert_eq!(up.center(), pos2(501.5, 315.0));
    // As high as it was, and farther from the node.
    assert_eq!((left.right(), left.top()), (up.left() - 3.0, 312.5));
    assert_eq!(badge.top(), 338.5, "where it always is");

    // 10 × 10 at (30, 12), right beside a card: there is no place to the left.
    let node = rect(101.0, 330.0, 10.0, 10.0);
    let [up, left, badge] = marks(node, rect(71.0, 318.0, 390.0, 600.0), &room());
    assert_eq!(up.min, pos2(109.0, 311.0));
    assert_eq!(left.min, pos2(100.0, 292.0), "over the first");
    assert_eq!(badge.min, pos2(100.0, 346.0));
}

#[test]
fn marks_keep_off_each_other_the_node_and_the_names_everywhere() {
    let sides = [1.0, 10.0, 24.0, 40.0, 80.0, 160.0, 342.0];
    let sizes = sides.map(|width| sides.map(|height| vec2(width, height)));
    // In the frame; the last one sticks out.
    let places = [
        vec2(2.0, 300.0),
        vec2(16.0, 8.0),
        vec2(24.0, 24.0),
        vec2(30.0, 12.0),
        vec2(48.0, 300.0),
        vec2(100.0, 160.0),
        vec2(150.0, 400.0),
        vec2(-20.0, -14.0),
    ];
    // The middle of the node: on the free board, and at each of its ends.
    let looks = [
        pos2(500.0, 350.0),
        pos2(102.0, 350.0),
        pos2(130.0, 60.0),
        pos2(890.0, 350.0),
        pos2(250.0, 650.0),
        pos2(600.0, 652.0),
    ];
    let mut room = with_controls();
    for zoom in [0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.5, 0.75, 1.0, 2.0] {
        for (size, place) in sizes.iter().flatten().flat_map(|s| places.map(|p| (*s, p))) {
            for middle in looks {
                let node = Rect::from_center_size(middle, size * zoom).round_to_pixels(2.0);
                let frame = vec2(390.0, 844.0) * zoom;
                let frame = Rect::from_min_size(node.min - place * zoom, frame);
                let name = Rect::from_min_size(frame.min - vec2(0.0, 32.0), vec2(49.0, 19.0));
                room.names = Vec::from_iter((frame.width() > 49.0).then_some(name));
                let [_, _, badge] = placed(node, frame, &room);
                assert!(badge.is_some(), "{size} at {place}, {zoom}, on {middle}");
            }
        }
    }
}

#[test]
fn the_badge_goes_beside_a_node_that_is_taken_inside() {
    let mut room = room();
    // Five points of a frame are left over the zoom controls, and its name is above it.
    let frame = rect(300.0, 645.0, 132.0, 287.0);
    room.names = vec![rect(300.0, 613.0, 121.0, 19.0)];
    let place = badge(frame, BADGE, &room);
    assert_eq!(place, Some(rect(438.0, 632.0, 70.0, 18.0)));
    // To the left where the free board ends at the right.
    let frame = frame.translate(vec2(468.0, 0.0));
    room.names = vec![rect(768.0, 613.0, 121.0, 19.0)];
    let place = badge(frame, BADGE, &room);
    assert_eq!(place, Some(rect(692.0, 632.0, 70.0, 18.0)));

    // The bar at the top of a frame has a label where the badge would be.
    room.names.clear();
    let (node, frame) = (
        rect(400.0, 646.0, 80.0, 40.0),
        rect(384.0, 638.0, 390.0, 844.0),
    );
    let [up, _, badge_at] = placed(node, frame, &room);
    assert_eq!(up.unwrap().min, pos2(443.0, 627.0));
    assert_eq!(badge_at.unwrap().min, pos2(486.0, 632.0));

    // A name fills all there is.
    room.areas = vec![rect(100.0, 50.0, 90.0, 40.0)];
    room.names = vec![rect(100.0, 50.0, 90.0, 40.0)];
    assert_eq!(badge(rect(90.0, 40.0, 200.0, 200.0), BADGE, &room), None);
}

#[test]
fn a_thin_node_beside_the_top_of_the_zoom_controls_has_its_marks() {
    let room = with_controls();
    let frame = rect(130.0, 200.0, 390.0, 844.0);
    // In the margin over the controls, and in the one left of them.
    let [_, left, badge_at] = marks(rect(400.0, 652.0, 80.0, 1.0), frame, &room);
    assert_eq!(badge_at.min, pos2(405.0, 628.0), "above");
    assert_eq!(left.bottom(), 650.0);
    let [_, left, badge_at] = marks(rect(180.0, 658.0, 80.0, 1.0), frame, &room);
    assert_eq!(badge_at.min, pos2(185.0, 665.0), "below");
    assert_eq!(left.top(), 662.0);
    // Behind the controls.
    assert_eq!(badge(rect(400.0, 658.0, 80.0, 1.0), BADGE, &room), None);
}

/// A frame with a column, a component on another page and an instance of it.
fn tab() -> Tab {
    let mut tab = fixture::tab(json!([
        node("home", None, "page", json!({})),
        node(
            "screen",
            Some("home"),
            "frame",
            json!({"width":390,"height":600})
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
            json!({"x":16,"y":8.5,"width":24,"height":20,"fill":"#112233"})
        ),
    ]));
    fixture::load(&mut tab);
    tab
}

/// The computed bounds of a node, `[x, y, width, height]` in its frame.
fn bounds(tab: &Tab, id: &str) -> [f64; 4] {
    let bounds = tab.model.bounds("", None, &[id.to_owned()]).pop().unwrap();
    assert_eq!(bounds.frame_id, "screen");
    [bounds.x, bounds.y, bounds.width, bounds.height].map(f64::from)
}

#[test]
fn a_virtual_child_is_measured_in_the_frame_of_its_instance() {
    let tab = tab();
    let [x, y, width, height] = bounds(&tab, "use/dot");
    assert_eq!(distance(x).unwrap(), "56");
    assert_eq!(distance(y).unwrap(), "129");
    assert_eq!(size(width, height), "24 × 20");
    let on_window = |id: &str| {
        let [x, y, width, height] = tab.shape(id).unwrap().rect.map(|side| side as f32);
        rect(200.0 + x, 100.0 + y, width, height)
    };
    let (dot, screen) = (on_window("use/dot"), on_window("screen"));
    let (up, left) = (Line::up(dot, screen), Line::left(dot, screen));
    let long = |line: Line| (line.run.from - line.run.to).round_to_pixels(8.0);
    assert_eq!((long(up), long(left)), (129.0, 56.0));
}
