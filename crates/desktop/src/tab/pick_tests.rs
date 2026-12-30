use super::{
    super::fixture::{self, load, node},
    *,
};
use serde_json::{json, Value};
use std::time::Instant;

fn part(id: &str, parent: &str, [x, y, width, height]: [i32; 4]) -> Value {
    let look = json!({"x":x,"y":y,"width":width,"height":height,"fill":"#112233"});
    node(id, Some(parent), "rectangle", look)
}

/// A frame with a card of nodes, one over the other, and an instance; and a frame beside it.
fn nodes() -> Value {
    json!([
        node("home", None, "page", json!({})),
        node(
            "screen",
            Some("home"),
            "frame",
            json!({"width":400,"height":600})
        ),
        node(
            "card",
            Some("screen"),
            "frame",
            json!({"x":50,"y":50,"width":200,"height":200,"clip":true})
        ),
        node(
            "absent",
            Some("card"),
            "rectangle",
            json!({"width":200,"height":200,"visible":false})
        ),
        part("base", "card", [0, 0, 150, 150]),
        part("cover", "card", [50, 50, 200, 100]),
        node(
            "use",
            Some("screen"),
            "instance",
            json!({"componentId":"part","x":20,"y":300})
        ),
        node(
            "beside",
            Some("home"),
            "frame",
            json!({"width":400,"height":600})
        ),
        node("parts", None, "page", json!({})),
        node(
            "part",
            Some("parts"),
            "frame",
            json!({"component":{"name":"Part"},"width":100,"height":80})
        ),
        part("dot", "part", [10, 10, 20, 20]),
    ])
}

fn tab() -> Tab {
    let mut tab = fixture::tab(nodes());
    load(&mut tab);
    tab
}

/// The point of the canvas over a point of a frame.
fn over(tab: &Tab, frame: &str, x: f64, y: f64) -> (f64, f64) {
    let [left, top, ..] = tab.frame_shape(frame).unwrap().rect;
    tab.camera.canvas(left + x, top + y)
}

#[test]
fn a_pointer_that_rests_makes_no_second_hit_test() {
    let mut tab = tab();
    let (x, y) = over(&tab, "screen", 120.0, 120.0);
    for _ in 0..3 {
        assert_eq!(tab.hit_at(x, y).as_deref(), Some("cover"));
    }
    // The press after it has the answer already.
    tab.select_at(x, y);
    assert_eq!((tab.selection(), tab.hit_tests()), (Some("cover"), 1));
    // Also for a point with nothing there.
    let (away_x, away_y) = over(&tab, "screen", -30.0, -30.0);
    assert_eq!(tab.hit_at(away_x, away_y), None);
    assert_eq!(tab.hit_at(away_x, away_y), None);
    assert_eq!(tab.hit_tests(), 2);
    // The board moves under it, or shows something else.
    tab.camera.x += 60.0;
    assert_eq!(tab.hit_at(x, y).as_deref(), Some("base"));
    let mut nodes = nodes();
    nodes[4]["props"]["visible"] = json!(false);
    fixture::receive(&mut tab, 2, nodes);
    load(&mut tab);
    assert_eq!(tab.hit_at(x, y).as_deref(), Some("card"));
    assert_eq!(tab.hit_tests(), 4);
}

#[test]
fn the_layers_at_a_point_are_listed_from_the_top_down() {
    let mut tab = tab();
    let mut at = |frame: &str, x: f64, y: f64, most: usize| {
        let (x, y) = over(&tab, frame, x, y);
        let layers = tab.layers_at(x, y, most);
        assert_eq!(layers.first(), tab.hit_at(x, y).as_ref());
        layers
    };
    assert_eq!(
        at("screen", 120.0, 120.0, 8),
        ["cover", "base", "card", "screen"]
    );
    assert_eq!(at("screen", 120.0, 120.0, 2), ["cover", "base"]);
    // What the card clips is not there.
    assert_eq!(at("screen", 280.0, 120.0, 8), ["screen"]);
    assert_eq!(at("screen", 35.0, 315.0, 8), ["use/dot", "use", "screen"]);
    assert_eq!(at("beside", 10.0, 10.0, 8), ["beside"]);
    assert!(at("screen", -30.0, -30.0, 8).is_empty());
}

#[test]
fn a_frame_that_is_not_computed_is_a_layer_too() {
    let mut tab = fixture::tab(nodes());
    fixture::step(&mut tab);
    assert!(tab.model.frame("screen").is_none());
    let (x, y) = over(&tab, "screen", 120.0, 120.0);
    assert_eq!(tab.hit_at(x, y).as_deref(), Some("screen"));
    assert_eq!(tab.layers_at(x, y, 8), ["screen"]);
}

#[test]
fn steps_go_to_the_first_child_on_show_and_back_to_the_parent() {
    let mut tab = tab();
    let mut walk = |from: &str, step: fn(&mut Tab)| {
        tab.select(Some(from.into()));
        step(&mut tab);
        tab.selection().map(str::to_owned).unwrap()
    };
    assert_eq!(walk("screen", Tab::select_child), "card");
    assert_eq!(
        walk("card", Tab::select_child),
        "base",
        "`absent` is hidden"
    );
    assert_eq!(walk("base", Tab::select_child), "base", "it has none");
    assert_eq!(walk("use", Tab::select_child), "use/dot");
    assert_eq!(walk("use/dot", Tab::select_parent), "use");
    assert_eq!(walk("use", Tab::select_parent), "screen");
    assert_eq!(walk("absent", Tab::select_parent), "card");
    assert_eq!(walk("screen", Tab::select_parent), "screen");
    tab.select(None);
    tab.select_child();
    tab.select_parent();
    assert_eq!(tab.selection(), None);
}

/// A page of `frames` frames with 117 nodes each: cards with rows of three in them.
fn page(frames: usize) -> Tab {
    let mut nodes = vec![node("home", None, "page", json!({}))];
    for frame in 0..frames {
        let screen = format!("screen-{frame}");
        let look = json!({"width":400,"height":1000,"fill":"#ffffff"});
        nodes.push(node(&screen, Some("home"), "frame", look));
        for card in 0..29 {
            let id = format!("{screen}-{card}");
            let (x, y) = (card % 5 * 80, card / 5 * 160);
            let look = json!({"x":x,"y":y,"width":70,"height":150,"clip":true});
            nodes.push(node(&id, Some(&screen), "frame", look));
            for row in 0..3 {
                let at = [5, 5 + row * 45, 60, 40];
                nodes.push(part(&format!("{id}-{row}"), &id, at));
            }
        }
    }
    let mut tab = fixture::tab(json!(nodes));
    load(&mut tab);
    tab
}

/// `cargo test --release -p fagent-desktop --lib hit_tests_on_a_page -- --ignored --nocapture`,
/// on a machine that has nothing else to do.
#[test]
#[ignore = "measures time"]
fn hit_tests_on_a_page_of_7000_nodes_take_less_than_half_a_millisecond() {
    const ROUNDS: usize = 200;
    // Microseconds for one, in the middle of the times and the longest but for 1 %.
    let measure = |tab: &mut Tab, x: f64, y: f64| {
        let (x, y) = over(tab, "screen-0", x, y);
        let mut times: Vec<f64> = (0..ROUNDS)
            .map(|round| {
                // Never the same point twice.
                let x = x + round as f64 * 1e-6;
                let start = Instant::now();
                std::hint::black_box(tab.hit_at(x, y));
                start.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        times.sort_by(f64::total_cmp);
        (times[ROUNDS / 2], times[ROUNDS * 99 / 100])
    };
    let (mut one, mut many) = (page(1), page(60));
    let count = |tab: &Tab| {
        tab.model
            .placed()
            .map(|f| f.scene.nodes.len())
            .sum::<usize>()
    };
    assert!(count(&many) > 7_000, "{}", count(&many));
    // On a row, on the frame with every node of it under test, and beside all frames.
    for (what, x, y) in [
        ("a row", 20.0, 20.0),
        ("a frame", 75.0, 990.0),
        ("nothing", -30.0, -30.0),
    ] {
        let (alone, _) = measure(&mut one, x, y);
        let (middle, longest) = measure(&mut many, x, y);
        println!("{what}: {middle:.1} µs, p99 {longest:.1} µs; {alone:.1} µs with one frame");
        assert!(longest < 500.0, "{what}: {longest} µs");
        // The other 59 frames cost a look at each of their boxes.
        assert!(middle < alone + 20.0, "{what}: {middle} µs, not {alone}");
    }
}
