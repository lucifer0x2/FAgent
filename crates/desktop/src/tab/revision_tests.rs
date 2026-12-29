//! What a tab keeps when a revision arrives, and what a click finds until that is on the board.
use super::fixture::{self, load, node, step};
use super::*;
use crate::board::Area;
use serde_json::{json, Value};

const AREA: Area = Area {
    x: 0.0,
    y: 0.0,
    width: 1000.0,
    height: 800.0,
};

fn frame(id: &str, page: &str, width: u32) -> Value {
    let look = json!({"width":width,"height":4000,"fill":"#ffffff"});
    node(id, Some(page), "frame", look)
}

fn button(id: &str, parent: &str) -> Value {
    let look = json!({"x":100,"y":100,"width":200,"height":60,"fill":"#112233"});
    node(id, Some(parent), "rectangle", look)
}

/// Two pages with a frame each, and `more`.
fn pages(more: &[Value]) -> Value {
    let mut nodes = vec![
        node("home", None, "page", json!({})),
        node("other", None, "page", json!({})),
        frame("f", "home", 400),
        frame("g", "other", 400),
    ];
    nodes.extend_from_slice(more);
    json!(nodes)
}

/// Selects what is at a point of frame `f`.
fn click(tab: &mut Tab, x: f64, y: f64) -> Option<String> {
    let at = &tab.board().frames[0];
    let (x, y) = tab.camera.canvas(at.x + x, at.y + y);
    tab.select(None);
    tab.select_at(x, y);
    tab.selection().map(str::to_owned)
}

#[test]
fn a_click_finds_the_node_that_is_drawn_while_its_frame_is_behind() {
    let mut tab = fixture::tab(pages(&[button("button", "f")]));
    load(&mut tab);
    assert_eq!(click(&mut tab, 150.0, 130.0).as_deref(), Some("button"));

    // The next revision waits for an image.
    let photo = json!({"assetId":"photo","width":30,"height":20});
    let photo = node("photo", Some("f"), "image", photo);
    fixture::receive(&mut tab, 2, pages(&[button("button", "f"), photo.clone()]));
    while tab.has_work() {
        step(&mut tab);
    }
    assert_eq!((tab.remaining(), tab.take_requests().len()), (1, 1));
    assert_eq!(click(&mut tab, 150.0, 130.0).as_deref(), Some("button"));
    assert_eq!(click(&mut tab, 350.0, 900.0).as_deref(), Some("f"));

    // The next one cannot be computed: what is drawn stays.
    let mut nodes = pages(&[button("button", "f")]);
    nodes[2] = frame("f", "home", 5000);
    fixture::receive(&mut tab, 3, nodes);
    load(&mut tab);
    assert!(tab.frame_error("f").is_some());
    assert_eq!(click(&mut tab, 150.0, 130.0).as_deref(), Some("button"));

    // What is drawn there does not exist any more.
    let mut nodes = pages(&[]);
    nodes[2] = frame("f", "home", 5000);
    fixture::receive(&mut tab, 4, nodes);
    load(&mut tab);
    assert!(tab.shape("button").is_some());
    assert_eq!(click(&mut tab, 150.0, 130.0).as_deref(), Some("f"));
}

/// `f` and `h` side by side with `button` at `at` in one of them, and an image to wait for in
/// those that `wait`.
fn moved(parent: &str, at: [f64; 2], wait: &[&str]) -> Value {
    let look = json!({"x":at[0],"y":at[1],"width":200,"height":60,"fill":"#112233"});
    let mut nodes = vec![
        frame("h", "home", 400),
        node("button", Some(parent), "rectangle", look),
    ];
    nodes.extend(wait.iter().map(|frame| {
        let photo = json!({"assetId":"photo","width":30,"height":20});
        node(&format!("photo of {frame}"), Some(frame), "image", photo)
    }));
    pages(&nodes)
}

#[test]
fn a_node_in_two_frames_has_its_size_and_its_place_from_the_same_one() {
    for (from, to) in [("f", "h"), ("h", "f")] {
        // The frame it left still shows it, then the one it came to does not show it yet.
        for (wait, shown, at) in [
            (&[from][..], to, [150.0, 900.0]),
            (&[from, to][..], from, [20.0, 100.0]),
        ] {
            let mut tab = fixture::tab(moved(from, [20.0, 100.0], &[]));
            load(&mut tab);
            tab.select(Some("button".into()));
            fixture::receive(&mut tab, 2, moved(to, [150.0, 900.0], wait));
            while tab.has_work() {
                step(&mut tab);
            }
            assert_eq!(tab.remaining(), wait.len());
            let holds = |id: &&str| tab.model.frame(id).unwrap().node("button").is_some();
            assert!(holds(&from), "it is there twice, or only there");
            assert_eq!(holds(&to), shown == to);

            let bounds = tab.selected_bounds().unwrap();
            assert_eq!(bounds.frame_id, shown, "{from} to {to}, {wait:?}");
            assert_eq!([bounds.x, bounds.y].map(f64::from), at);
            let [x, y, ..] = tab.shape("button").unwrap().rect;
            let [left, top, ..] = tab.shape(shown).unwrap().rect;
            assert_eq!(
                [x - left, y - top].map(f64::round),
                at,
                "{from} to {to}, {wait:?}"
            );
        }
    }
}

#[test]
fn a_revision_that_cannot_be_read_does_not_take_the_one_before_it_away() {
    let mut tab = Tab::new("p".into(), "P".into());
    fixture::receive(&mut tab, 5, pages(&[]));
    tab.refuse("a node nobody knows".into());
    load(&mut tab);
    assert_eq!(tab.document().map(|document| document.revision), Some(5));
    assert_eq!(tab.error.as_deref(), Some("a node nobody knows"));
    fixture::receive(&mut tab, 7, pages(&[]));
    load(&mut tab);
    assert_eq!(tab.document().map(|document| document.revision), Some(7));
    assert_eq!(tab.error, None);
}

#[test]
fn a_page_that_is_gone_takes_its_move_and_its_goal_along() {
    for goal in [None, Some("button")] {
        let mut tab = fixture::tab(pages(&[button("button", "f")]));
        load(&mut tab);
        tab.steer(0.0, AREA);
        tab.zoom_to(8.0, AREA, 1.0);
        tab.steer(1.1, AREA);
        if let Some(node) = goal {
            tab.focus(node.into());
        }
        let left = json!([
            node("other", None, "page", json!({})),
            frame("g", "other", 400)
        ]);
        fixture::receive(&mut tab, 2, left);
        load(&mut tab);
        assert_eq!(tab.page().map(|page| page.id.as_str()), Some("other"));
        for now in [1.2, 2.0, 9.0] {
            tab.steer(now, AREA);
        }
        let camera = tab.camera;
        tab.fit();
        tab.steer(10.0, AREA);
        tab.steer(20.0, AREA);
        assert_eq!(camera, tab.camera, "all of the page shows, {goal:?}");
    }
}

/// An instance `use` of the component `of`. There are `second` and `card`, which has a badge from
/// a third one, and a title is in `title`.
fn cards(of: &str, title: Option<&str>) -> Value {
    let component = |id: &str| {
        let look = json!({"component":{"name":id},"width":300,"height":200});
        node(id, Some("other"), "frame", look)
    };
    let instance = |id: &str, parent: &str, of: &str| {
        let look = json!({"componentId":of,"x":0,"y":0});
        node(id, Some(parent), "instance", look)
    };
    let mut nodes = vec![
        instance("use", "f", of),
        component("card"),
        instance("badge", "card", "dot"),
        component("second"),
        component("dot"),
        button("mark", "dot"),
        node("group", Some("card"), "group", json!({})),
    ];
    nodes.extend(title.map(|parent| button("title", parent)));
    pages(&nodes)
}

#[test]
fn a_selection_ends_with_its_node() {
    let start = || cards("card", Some("group"));
    let after = |selected: &str, nodes: Value| {
        let mut tab = fixture::tab(start());
        load(&mut tab);
        tab.select(Some(selected.into()));
        fixture::receive(&mut tab, 2, nodes);
        load(&mut tab);
        assert_eq!(tab.page().map(|page| page.id.as_str()), Some("home"));
        tab.selection().map(str::to_owned)
    };
    for kept in ["f", "use", "use/title", "use/badge", "use/badge/mark"] {
        assert_eq!(after(kept, start()).as_deref(), Some(kept));
    }
    let in_the_card = cards("card", Some("card"));
    assert_eq!(
        after("use/title", in_the_card).as_deref(),
        Some("use/title")
    );
    // Deleted in the component, or in another one now.
    assert_eq!(after("use/title", cards("card", None)), None);
    assert_eq!(after("use/title", cards("card", Some("second"))), None);
    // The instance is of another component now.
    let other = || cards("second", Some("group"));
    assert_eq!(after("use/title", other()), None);
    assert_eq!(after("use/badge/mark", other()), None);
    assert_eq!(after("use", other()).as_deref(), Some("use"));
    // On another page now.
    let mut moved = start();
    let mut nodes = moved.as_array_mut().unwrap().iter_mut();
    let instance = nodes.find(|node| node["id"] == "use").unwrap();
    instance["parentId"] = json!("g");
    assert_eq!(after("use", moved.clone()), None);
    assert_eq!(after("use/title", moved), None);
}
