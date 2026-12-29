use super::*;
use crate::tab::{
    fixture::{self, node},
    Tab,
};
use serde_json::json;

const LABEL: Vec2 = vec2(30.0, 16.0);
const BADGE: Vec2 = vec2(70.0, 18.0);

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(width, height))
}

/// A free board of 800 × 600 at (100, 50).
fn room() -> Room {
    Room {
        areas: vec![rect(100.0, 50.0, 800.0, 600.0)],
        names: Vec::new(),
        pixels_per_point: 2.0,
    }
}

/// Both labels and the badge, as they go together.
fn marks(node: Rect, frame: Rect, room: &Room) -> [Rect; 3] {
    let up = Line::up(node, frame).label(LABEL, room).unwrap();
    let left = Line::left(node, frame).label(LABEL, room).unwrap();
    let badge = badge(node, BADGE, room, &[up, left]).unwrap();
    for (a, b) in [(up, left), (up, badge), (left, badge)] {
        assert!(!a.intersects(b), "{a:?} {b:?}");
    }
    [up, left, badge]
}

/// The ends of a line, from the first dash at the node to the last one.
fn drawn(line: Line) -> Rect {
    let dashes = line.dashes(Rect::EVERYTHING, 2.0);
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
        for dash in over.dashes(Rect::EVERYTHING, 2.0) {
            assert!(!dash.intersects(up), "{x} {y}");
        }
        for dash in beside.dashes(Rect::EVERYTHING, 2.0) {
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
    let dashes = Line::up(node, frame).dashes(rect(0.0, 0.0, 1000.0, 700.0), 2.0);
    assert!((49..=51).contains(&dashes.len()), "{}", dashes.len());
    // A line that passes beside the free board has none.
    let hidden = rect(20.0, 350.0, 40.0, 40.0);
    assert_eq!(Line::up(hidden, frame).label(LABEL, &room()), None);
    // What is seen is short, and the label stays in the free board.
    let near = rect(105.0, 350.0, 100.0, 50.0);
    let label = Line::left(near, frame).label(LABEL, &room()).unwrap();
    assert_eq!((label.left(), label.bottom()), (100.0, 372.0));
}

#[test]
fn dashes_keep_their_size_and_move_with_the_node() {
    let frame = rect(200.0, 100.0, 390.0, 500.0);
    let node = |y: f32| rect(300.0, y, 100.0, 60.0);
    for y in [250.0, 251.5, 252.0] {
        let dashes = Line::up(node(y), frame).dashes(Rect::EVERYTHING, 2.0);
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
    let badge = |node: Rect| badge(node, BADGE, &room, &[]);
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

#[test]
fn beside_the_zoom_controls_there_is_room_too() {
    let mut room = room();
    room.areas.push(rect(100.0, 650.0, 200.0, 80.0));
    // The bottom bar of a screen, all of it lower than the top of the controls.
    let (node, frame) = (
        rect(150.0, 655.0, 500.0, 30.0),
        rect(150.0, 100.0, 500.0, 600.0),
    );
    let badge = badge(node, BADGE, &room, &[]).unwrap();
    assert_eq!((badge.right(), badge.top()), (300.0, 691.0));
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
    let place = badge(frame, BADGE, &room, &[]).unwrap();
    assert_eq!(place.bottom(), 634.0, "inside: its name is above it");
    // The name of a frame in the next row.
    let frame = rect(300.0, 300.0, 97.0, 200.0);
    room.names.push(rect(300.0, 508.0, 90.0, 19.0));
    assert_eq!(badge(frame, BADGE, &room, &[]).unwrap().bottom(), 494.0);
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
    let long = |line: Line| (line.from - line.to).round_to_pixels(8.0);
    assert_eq!((long(up), long(left)), (129.0, 56.0));
}
