use super::super::fixture::{self, load, node, step};
use super::*;
use serde_json::json;

const AREA: Area = Area {
    x: 278.0,
    y: 0.0,
    width: 864.0,
    height: 723.0,
};
/// Longer than any move.
const LATER: f64 = 10.0;

/// Two frames of a page (`tall` hugs 900 px of content), an instance, and a frame elsewhere.
fn tab() -> Tab {
    fixture::tab(json!([
        node("home", None, "page", json!({})),
        node(
            "tall",
            Some("home"),
            "frame",
            json!({"width":390,"height":"hug","layout":{"mode":"column"}})
        ),
        node(
            "tall-body",
            Some("tall"),
            "rectangle",
            json!({"width":390,"height":900,"fill":"#112233"})
        ),
        node(
            "wide",
            Some("home"),
            "frame",
            json!({"width":1000,"height":700,"radius":32,"cornerSmoothing":0.5})
        ),
        node(
            "button",
            Some("wide"),
            "rectangle",
            json!({"x":600,"y":500,"width":300,"height":60,"fill":"#112233"})
        ),
        node(
            "gone",
            Some("wide"),
            "rectangle",
            json!({"visible":false,"width":10,"height":10})
        ),
        node(
            "copy",
            Some("wide"),
            "instance",
            json!({"componentId":"master","x":20,"y":20})
        ),
        node("masters", None, "page", json!({})),
        node(
            "master",
            Some("masters"),
            "frame",
            json!({"component":{"name":"Card"},"width":200,"height":100})
        ),
        node(
            "title",
            Some("master"),
            "rectangle",
            json!({"x":10,"y":10,"width":180,"height":20,"fill":"#445566"})
        ),
    ]))
}

fn loaded() -> Tab {
    let mut tab = tab();
    load(&mut tab);
    for frame in ["tall", "wide"] {
        assert_eq!(tab.frame_error(frame), None);
    }
    tab.steer(0.0, AREA);
    tab
}

/// The center of `rect` on the canvas.
fn center(tab: &Tab, [x, y, width, height]: [f64; 4]) -> (f64, f64) {
    tab.camera.canvas(x + width / 2.0, y + height / 2.0)
}

fn assert_centered(tab: &Tab, rect: [f64; 4], (x, y): (f64, f64)) {
    let at = center(tab, rect);
    assert!((at.0 - x).abs() < 1e-6, "{at:?}");
    assert!((at.1 - y).abs() < 1e-6, "{at:?}");
}

const MIDDLE: (f64, f64) = (710.0, 361.5);
/// The middle of what is left under a frame's name.
const UNDER_LABEL: (f64, f64) = (710.0, 377.5);

#[test]
fn revealing_a_node_of_another_page_opens_it_there() {
    let mut tab = loaded();
    tab.select(Some("copy".into()));
    tab.reveal("nowhere");
    assert_eq!((tab.selection(), tab.is_moving()), (Some("copy"), false));
    tab.reveal("master");
    assert_eq!(tab.page().unwrap().id, "masters");
    assert_eq!(tab.selection(), Some("master"));
    assert_eq!(tab.reveal_layer(), Some(0));
    load(&mut tab);
    for now in [0.0, LATER, 2.0 * LATER] {
        tab.steer(now, AREA);
    }
    assert!(!tab.is_moving());
    assert_centered(&tab, tab.board().extent(), UNDER_LABEL);
    // On the page that is open, the camera moves without a new look at it.
    tab.reveal("title");
    assert_eq!(tab.selection(), Some("title"));
    assert!(tab.is_moving() && tab.placed);
}

#[test]
fn a_node_that_is_not_on_the_board_yet_is_gone_to_once_it_is() {
    let commit = |tab: &mut Tab| {
        let page = |id: &str| node(id, None, "page", json!({}));
        let frame = |id: &str, page: &str| {
            let side = json!({"width":10,"height":10});
            node(id, Some(page), "frame", side)
        };
        let nodes = json!([
            page("home"),
            frame("old", "home"),
            page("masters"),
            page("next"),
            frame("new", "next"),
        ]);
        fixture::receive(tab, 2, nodes);
    };
    let page = |tab: &Tab| tab.page().unwrap().id.clone();
    // Before anything has come, and with an older revision on the board.
    for mut tab in [Tab::new("p".into(), "P".into()), loaded()] {
        if tab.document().is_some() {
            commit(&mut tab);
        }
        tab.go_to("new");
        commit(&mut tab);
        step(&mut tab);
        assert_eq!((&*page(&tab), tab.selection()), ("next", Some("new")));
        assert_eq!(tab.focused(), Some("new"));
        // It is done: the next revision does not bring it back.
        tab.show_page("home");
        commit(&mut tab);
        step(&mut tab);
        assert_eq!((&*page(&tab), tab.selection()), ("home", None));
    }
    // What the user does meanwhile counts more.
    type Go = fn(&mut Tab);
    let elsewhere: [(Go, &str); 4] = [
        (|tab| tab.select(None), "home"),
        (|tab| tab.select_at(-1e6, -1e6), "home"),
        (|tab| tab.show_page("masters"), "masters"),
        (Tab::fail, "home"),
    ];
    for (go, to) in elsewhere {
        let mut tab = loaded();
        commit(&mut tab);
        tab.go_to("new");
        go(&mut tab);
        commit(&mut tab);
        step(&mut tab);
        assert_eq!((&*page(&tab), tab.selection()), (to, None));
    }
}

#[test]
fn the_first_look_jumps_to_the_page_and_follows_it_while_it_loads() {
    let column = json!({"width":390,"height":"hug","layout":{"mode":"column"}});
    let body = json!({"width":390,"height":900,"fill":"#112233"});
    let mut tab = fixture::tab(json!([
        node("home", None, "page", json!({})),
        node(
            "first",
            Some("home"),
            "frame",
            json!({"width":1000,"height":700})
        ),
        node("tall", Some("home"), "frame", column),
        node("tall-body", Some("tall"), "rectangle", body),
    ]));
    tab.steer(0.0, AREA);
    assert!(!tab.placed, "nothing to show yet");
    step(&mut tab);
    tab.steer(0.0, AREA);
    assert!(tab.placed && !tab.is_moving());
    let early = tab.board().extent();
    assert_centered(&tab, early, UNDER_LABEL);
    load(&mut tab);
    let extent = tab.board().extent();
    assert_eq!(tab.board().frames[1].height, 900.0);
    assert_ne!(early, extent, "its height was not known at the first look");
    tab.steer(0.0, AREA);
    assert!(!tab.is_moving());
    assert_centered(&tab, extent, UNDER_LABEL);
    // Settled: a later pass, even at another size, leaves the camera alone.
    let camera = tab.camera;
    tab.steer(
        1.0,
        Area {
            width: 500.0,
            ..AREA
        },
    );
    assert_eq!(tab.camera, camera);
}

#[test]
fn a_page_without_frames_gets_its_first_look_when_they_come() {
    let home = node("home", None, "page", json!({}));
    let mut tab = fixture::tab(json!([home]));
    load(&mut tab);
    tab.steer(0.0, AREA);
    assert!(!tab.placed && !tab.is_moving());
    assert_eq!(tab.saved().camera, None);
    let frame = json!({"width":3000,"height":900});
    let frame = node("frame", Some("home"), "frame", frame);
    fixture::receive(&mut tab, 2, json!([home, frame]));
    load(&mut tab);
    tab.steer(1.0, AREA);
    assert!(tab.placed && !tab.is_moving());
    assert_centered(&tab, tab.board().extent(), UNDER_LABEL);
    assert!(3000.0 * tab.camera.zoom < AREA.width, "all of it shows");
}

#[test]
fn a_frame_is_fitted_and_an_inner_node_centered_after_a_move() {
    let mut tab = loaded();
    let start = tab.camera;
    tab.focus("wide".into());
    tab.steer(1.0, AREA);
    assert!(tab.is_moving());
    assert_eq!(tab.camera, start, "it starts from where it is");
    tab.steer(1.1, AREA);
    assert!(tab.is_moving() && tab.camera != start);
    tab.steer(LATER, AREA);
    assert!(!tab.is_moving(), "no more passes are needed");
    let wide = tab.frame_shape("wide").unwrap();
    assert_eq!((wide.radii, wide.smoothing), ([32.0; 4], 0.5));
    // The same from what was authored, for as long as the frame is not computed.
    let at = tab
        .board()
        .frames
        .iter()
        .find(|at| at.id == "wide")
        .unwrap();
    assert_eq!(tab.empty_shape(at), wide);
    assert_centered(&tab, wide.rect, UNDER_LABEL);
    assert!((wide.rect[2] * tab.camera.zoom - 816.0).abs() < 1e-6);

    let zoom = tab.camera.zoom;
    tab.focus("button".into());
    tab.steer(LATER, AREA);
    tab.steer(2.0 * LATER, AREA);
    assert_eq!(tab.camera.zoom, zoom, "the node is clear at this zoom");
    assert_centered(&tab, tab.shape("button").unwrap().rect, MIDDLE);

    // A virtual instance child is found by its path.
    tab.focus("copy/title".into());
    tab.steer(30.0, AREA);
    tab.steer(40.0, AREA);
    let title = tab.shape("copy/title").expect("drawn under its virtual ID");
    assert_eq!([title.rect[2], title.rect[3]], [180.0, 20.0]);
    assert_centered(&tab, title.rect, MIDDLE);
}

#[test]
fn a_node_that_is_not_computed_yet_shows_its_frame_first() {
    let mut tab = tab();
    tab.focus("button".into());
    tab.steer(0.0, AREA);
    step(&mut tab);
    assert!(
        tab.shape("button").is_none(),
        "only the first frame is computed"
    );
    tab.steer(0.0, AREA);
    tab.steer(LATER, AREA);
    let frame = tab.frame_shape("wide").unwrap();
    assert_centered(&tab, frame.rect, UNDER_LABEL);
    load(&mut tab);
    tab.steer(LATER, AREA);
    assert!(tab.is_moving(), "now it goes on to the node");
    tab.steer(2.0 * LATER, AREA);
    assert_centered(&tab, tab.shape("button").unwrap().rect, MIDDLE);
}

#[test]
fn a_move_to_a_node_goes_on_to_where_the_latest_revision_has_it() {
    // No frame hugs its content: the board itself is known at once.
    let page = |y: u32, photo: bool| {
        let look = json!({"x":100,"y":y,"width":200,"height":60,"fill":"#112233"});
        let mut nodes = vec![
            node("home", None, "page", json!({})),
            node(
                "long",
                Some("home"),
                "frame",
                json!({"width":400,"height":3600}),
            ),
            node("button", Some("long"), "rectangle", look),
        ];
        if photo {
            let look = json!({"assetId":"photo","width":30,"height":20});
            nodes.push(node("photo", Some("long"), "image", look));
        }
        json!(nodes)
    };
    let mut tab = fixture::tab(page(100, false));
    load(&mut tab);
    tab.steer(0.0, AREA);
    fixture::receive(&mut tab, 2, page(3000, true));
    while tab.has_work() {
        step(&mut tab);
    }
    let mut requests = tab.take_requests();
    assert_eq!((requests.len(), tab.remaining()), (1, 1));
    tab.focus("button".into());
    tab.steer(1.0, AREA);
    tab.steer(LATER, AREA);
    let before = tab.shape("button").unwrap().rect;
    assert_centered(&tab, before, MIDDLE);
    assert!(!tab.is_moving(), "it rests until there is news");
    tab.image(requests.remove(0), None);
    load(&mut tab);
    tab.steer(LATER, AREA);
    tab.steer(2.0 * LATER, AREA);
    let after = tab.shape("button").unwrap().rect;
    assert_eq!(after[1] - before[1], 2900.0);
    assert_centered(&tab, after, MIDDLE);
    assert!(!tab.is_moving() && tab.steering.pending.is_none());
}

#[test]
fn a_hidden_node_settles_on_its_frame_and_other_pages_are_ignored() {
    let mut tab = loaded();
    tab.focus("gone".into());
    tab.steer(1.0, AREA);
    tab.steer(LATER, AREA);
    assert_centered(&tab, tab.frame_shape("wide").unwrap().rect, UNDER_LABEL);
    assert!(tab.steering.pending.is_none());
    for other in ["master", "nowhere", "home"] {
        let camera = tab.camera;
        tab.focus(other.into());
        tab.steer(LATER, AREA);
        assert!(
            !tab.is_moving() && tab.steering.pending.is_none(),
            "{other}"
        );
        assert_eq!(tab.camera, camera);
    }
}

#[test]
fn the_user_and_a_new_target_take_over_at_once() {
    let mut tab = loaded();
    tab.focus("wide".into());
    tab.steer(1.0, AREA);
    tab.steer(1.1, AREA);
    let between = tab.camera;
    tab.pan(5.0, -3.0);
    assert!(!tab.is_moving());
    tab.steer(1.2, AREA);
    assert_eq!(
        (tab.camera.x, tab.camera.y),
        (between.x + 5.0, between.y - 3.0)
    );

    tab.fit();
    tab.steer(2.0, AREA);
    tab.steer(2.1, AREA);
    let between = tab.camera;
    tab.focus("button".into());
    tab.steer(2.1, AREA);
    assert_eq!(tab.camera, between, "the new move starts mid-way");
    tab.zoom_at(2.0, 0.0, 0.0);
    assert!(!tab.is_moving());

    // Two quick zoom steps are two steps, not one from mid-way.
    let zoom = tab.camera.zoom;
    tab.zoom_step(true, AREA, 3.0);
    tab.steer(3.1, AREA);
    tab.zoom_step(true, AREA, 3.1);
    tab.steer(LATER, AREA);
    assert!((tab.camera.zoom - zoom * 1.25 * 1.25).abs() < 1e-9);
}

#[test]
fn a_camera_that_only_moves_stays_on_whole_pixels() {
    let mut tab = loaded();
    tab.set_pixels_per_point(1.5);
    let from = tab.camera;
    let whole = |tab: &Tab| {
        let near = |at: f64, from: f64| {
            let pixels = (at - from) * 1.5;
            (pixels - pixels.round()).abs() < 1e-6
        };
        near(tab.camera.x, from.x) && near(tab.camera.y, from.y)
    };
    // Steps shorter than a pixel add up.
    for step in 1..=100_u8 {
        tab.pan(0.21, -0.1);
        assert!(whole(&tab));
        let moved = f64::from(step) * 0.21;
        assert!((tab.camera.x - from.x - moved).abs() <= 0.5 / 1.5 + 1e-9);
    }
    assert!((tab.camera.y - from.y + 10.0).abs() <= 0.5 / 1.5 + 1e-9);

    // To a node that is clear at this zoom.
    tab.focus("button".into());
    let button = tab.shape("button").unwrap().rect;
    for time in 0..=40 {
        tab.steer(f64::from(time) / 100.0, AREA);
        assert_eq!(tab.camera.zoom, from.zoom);
        assert!(whole(&tab));
    }
    assert!(!tab.is_moving());
    let (x, y) = center(&tab, button);
    assert!((x - MIDDLE.0).abs() <= 0.5 && (y - MIDDLE.1).abs() <= 0.5);
}

#[test]
fn an_axis_without_input_stands_still() {
    let mut tab = loaded();
    tab.set_pixels_per_point(2.0);
    let from = tab.camera;
    // Half a pixel, shown as a whole one: the other half is owed.
    tab.pan(0.25, 0.0);
    for _ in 0..4 {
        tab.pan(0.0, 3.0);
        assert_eq!(tab.camera.x, from.x + 0.5);
    }
    assert_eq!(tab.camera.y, from.y + 12.0);
    tab.pan(0.25, 0.0);
    assert_eq!(tab.camera.x, from.x + 0.5, "the debt was kept");
}
