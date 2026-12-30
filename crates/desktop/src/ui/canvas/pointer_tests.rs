//! What the board says about the node under the pointer, in the whole shell.
use super::{free, on_screen, overlay::tests::Window};
use crate::{
    session::DevMode,
    tab::fixture::node,
    ui::{layout, theme, Tool},
};
use egui::{pos2, vec2, Color32, Event, Key, Modifiers, PointerButton, Pos2, Rect};
use serde_json::json;
use std::time::Duration;

impl Window {
    /// Where a point of a node's box is in the window, as a share of its sides.
    fn over(&self, id: &str, across: f64, down: f64) -> Pos2 {
        let [x, y, width, height] = self.tab.frame_shape(id).unwrap().rect;
        let (x, y) = (self.tab.camera).canvas(x + width * across, y + height * down);
        pos2(x as f32, y as f32 + layout::TOP_BAR)
    }

    /// The pointer goes there and rests.
    fn point_at(&mut self, at: Pos2) {
        self.pass(vec![Event::PointerMoved(at)]);
        self.settle();
    }

    /// [`Window::point_at`] a node: a point of its box where nothing is over it.
    fn hover(&mut self, id: &str, across: f64, down: f64) {
        let at = self.over(id, across, down);
        let camera = self.tab.camera;
        self.point_at(at);
        assert_eq!(self.tab.camera, camera);
        let (x, y) = (at.x.into(), (at.y - layout::TOP_BAR).into());
        assert_eq!(self.tab.hit_at(x, y).as_deref(), Some(id));
    }

    fn press(&mut self, at: Pos2, pressed: bool) {
        self.press_with(PointerButton::Primary, at, pressed);
    }

    fn press_with(&mut self, button: PointerButton, at: Pos2, pressed: bool) {
        self.pass(vec![Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }

    fn key(&mut self, key: Key, pressed: bool) {
        self.pass(vec![Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
    }

    /// The boxes of a node's outlines in a color; both have to be the same.
    fn outlined(&self, color: Color32) -> Vec<Rect> {
        let lined = self.lined.iter().filter(|(own, _)| *own == color);
        lined.map(|(_, rect)| *rect).collect()
    }

    /// Whether `id`, and nothing else, has the outline of the node under the pointer.
    fn is_hovered(&self, id: &str) -> bool {
        let canvas = Rect::from_min_size(pos2(0.0, layout::TOP_BAR), vec2(1.0, 1.0));
        let shape = self.tab.frame_shape(id).unwrap();
        let place = on_screen(&self.tab.camera, canvas, shape.rect);
        let outlines = self.outlined(theme::HOVER);
        let is_there = |at: &Rect| {
            let off = (at.min - place.min).abs() + (at.max - place.max).abs();
            off.max_elem() < 1.5
        };
        outlines.len() == 1 && outlines.iter().all(is_there)
    }

    /// Paddings and gaps.
    fn tints(&self) -> usize {
        let is_tint = |color: &Color32| (1..255).contains(&color.a()) && color.r() > color.b();
        let tints = self.filled.iter().filter(|(color, _)| is_tint(color));
        tints.count()
    }

    /// Lines and labels between nodes, and tints.
    fn measured(&self) -> usize {
        let is_red = |color: &Color32| *color == theme::MEASURE;
        self.filled.iter().filter(|(own, _)| is_red(own)).count()
    }

    fn sorted(&self) -> Vec<&str> {
        let mut written = self.on_board();
        written.sort_unstable();
        written
    }
}

#[test]
fn the_node_under_the_pointer_has_a_light_outline_and_nothing_else() {
    let mut window = Window::open();
    window.look_at("panel", 1.0);
    window.tab.select(None);
    window.hover("leaf", 0.5, 0.5);
    assert!(window.is_hovered("leaf"));
    assert!(window.on_board().is_empty(), "{:?}", window.on_board());
    assert!(window.outlined(theme::ACCENT).is_empty() && window.measured() == 0);
    // A child of an instance, and the root frame where nothing is on it.
    for (id, across, down) in [("use/dot", 0.5, 0.5), ("screen", 0.05, 0.5)] {
        window.hover(id, across, down);
        assert!(window.is_hovered(id), "{id}");
    }
    window.point_at(window.over("screen", -0.01, 0.5));
    assert!(window.outlined(theme::HOVER).is_empty());
    window.pass(vec![Event::PointerGone]);
    assert!(window.outlined(theme::HOVER).is_empty());
}

#[test]
fn a_turned_node_has_a_turned_outline_under_the_pointer_too() {
    let look = json!({"x":100,"y":200,"width":160,"height":40,"rotate":30,"fill":"#112233"});
    let mut window = Window::of(json!([
        node("home", None, "page", json!({})),
        node(
            "screen",
            Some("home"),
            "frame",
            json!({"width":390,"height":600})
        ),
        node("card", Some("screen"), "rectangle", look),
    ]));
    window.look_at("card", 1.0);
    window.tab.select(None);
    window.hover("card", 0.5, 0.5);
    assert!(window.is_hovered("card"), "the box around its corners");
    assert_eq!(window.outlines(), 1, "along its sides");
    let corner = window.over("card", 0.05, 0.95);
    window.point_at(corner);
    assert!(window.is_hovered("screen"), "it is not there");
}

#[test]
fn there_is_no_outline_where_a_press_would_not_pick_the_node() {
    let mut window = Window::open();
    window.look_at("panel", 1.0);
    window.tab.select(None);
    window.hover("leaf", 0.5, 0.5);
    let on_leaf = window.over("leaf", 0.5, 0.5);
    let none = |window: &Window| window.outlined(theme::HOVER).is_empty();

    window.tab.select(Some("leaf".into()));
    window.settle();
    assert!(none(&window), "it is the selected one");
    assert_eq!(window.outlined(theme::ACCENT).len(), 1);
    window.tab.select(None);

    window.state.tool = Tool::Hand;
    window.settle();
    assert!(none(&window), "the hand tool");
    window.state.tool = Tool::Select;
    window.key(Key::Space, true);
    assert!(none(&window), "the hand that the space bar lends");
    window.key(Key::Space, false);
    window.settle();
    assert!(window.is_hovered("leaf"));

    // The board drawn on under the zoom controls and the inspector.
    let camera = window.tab.camera;
    for card in [
        Window::cards().controls.center(),
        Window::cards().inspector.unwrap().center(),
    ] {
        window.tab.camera.x = camera.x + f64::from(card.x - on_leaf.x);
        window.tab.camera.y = camera.y + f64::from(card.y - on_leaf.y);
        window.point_at(card);
        assert!(none(&window), "a card is over it");
    }
    window.tab.camera = camera;

    window.point_at(on_leaf);
    assert!(window.is_hovered("leaf"));
    // The zoom menu.
    let zoom = Window::cards().controls.min + vec2(221.0, 24.0);
    window.point_at(zoom);
    window.press(zoom, true);
    window.press(zoom, false);
    window.point_at(on_leaf);
    assert!(none(&window), "a menu is open");
    window.key(Key::Escape, true);
    window.settle();
    assert!(window.is_hovered("leaf"));
}

#[test]
fn a_board_that_moves_has_no_outline_until_it_rests() {
    let mut window = Window::open();
    window.look_at("panel", 1.0);
    window.tab.select(None);
    window.hover("leaf", 0.3, 0.5);
    let at = window.over("leaf", 0.3, 0.5);
    let none = |window: &Window| window.outlined(theme::HOVER).is_empty();

    // Dragged, by a little: the node stays under the pointer.
    window.press(at, true);
    for step in 1..=3 {
        let moved = Event::PointerMoved(at + vec2(8.0 * step as f32, 0.0));
        window.pass(vec![moved]);
        assert!(none(&window), "dragged");
    }
    for _ in 0..12 {
        window.pass(Vec::new());
    }
    assert!(none(&window), "held still");
    window.press(at + vec2(24.0, 0.0), false);
    window.settle();
    assert!(window.is_hovered("leaf"));

    // Two fingers on the trackpad.
    let step = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -6.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Trackpad,
        modifiers: Modifiers::NONE,
    };
    let tests = window.tab.hit_tests();
    window.pass(vec![step]);
    assert!(none(&window), "scrolled");
    // Between two steps it does not flicker.
    assert!(window.pass(Vec::new()) < Duration::from_secs(1) && none(&window));
    assert_eq!(window.tab.hit_tests(), tests);
    window.settle();
    assert!(window.is_hovered("leaf"));

    // The camera on its way.
    window.tab.focus("panel".into());
    window.pass(Vec::new());
    assert!(window.tab.is_moving() && none(&window));
    window.settle();
    assert_eq!(window.outlined(theme::HOVER).len(), 1);
}

#[test]
fn the_distances_to_another_node_take_the_place_of_those_to_the_frame() {
    let mut window = Window::open();
    // X and Y of the inspector are two of the four distances from the edges of the frame. At 800 %
    // the pointer finds only the panel beside it, which is 300 × 160.
    let from_screen = ["220.13", "257.17", "339.88", "52.5", "80.33 × 40"];
    let from_panel = ["12.5", "20.13", "207.17", "80.33 × 40", "99.88"];
    for (zoom, under, across, down, expected) in [
        (0.1, "screen", 0.05, 0.9, from_screen),
        (1.0, "screen", 0.05, 0.9, from_screen),
        (8.0, "panel", 0.2, 0.08, from_panel),
    ] {
        window.pass(vec![Event::PointerGone]);
        window.look_at("leaf", zoom);
        assert_eq!(window.inspected(), ["52.5", "220.13", "80.33", "40"]);
        assert_eq!(window.sorted(), ["220.13", "52.5", "80.33 × 40"]);
        window.hover(under, across, down);
        assert_eq!(window.sorted(), expected, "{zoom}");
        assert!(window.is_hovered(under) && window.measured() > 0, "{zoom}");
    }
}

#[test]
fn nodes_apart_have_the_gaps_between_them_and_touching_ones_none() {
    let mut window = Window::open();
    window.look_at("stack", 1.0);
    // Two rows of the stack, 30 high with 8 between.
    window.tab.select(Some("first".into()));
    window.hover("second", 0.5, 0.5);
    assert_eq!(window.sorted(), ["60 × 30", "8"]);
    assert!(window.is_hovered("second"));
    assert_eq!(window.outlined(theme::ACCENT).len(), 1);
    // `use` is at 250, 400: 30 + 60 to the left, and beside it.
    window.hover("use", 0.7, 0.9);
    assert_eq!(window.sorted(), ["160", "60 × 30"]);
    // `leaf`, 80.33 × 40 at 52.5, 220.126, is above it, 390 − 260.126 px.
    window.hover("leaf", 0.5, 0.5);
    assert_eq!(window.sorted(), ["129.88", "60 × 30"]);
}

#[test]
fn a_node_of_another_frame_has_its_outline_alone() {
    let mut window = Window::open();
    window.look_at("leaf", 0.5);
    let before = window.sorted().join(" ");
    window.hover("next", 0.5, 0.5);
    assert!(window.is_hovered("next"));
    assert_eq!(window.sorted().join(" "), before);
    assert_eq!(window.measured(), 0);
}

#[test]
fn a_stack_under_the_pointer_shows_its_padding_and_its_gaps() {
    let mut window = Window::open();
    window.look_at("stack", 1.0);
    let before = window.sorted().join(" ");
    assert_eq!(before, "20 200 × 150 380");
    window.hover("stack", 0.9, 0.5);
    // Beside the size and the place: 10 on every side, and the gap of 8.
    let expected = ["10", "10", "10", "10", "20", "200 × 150", "380", "8"];
    assert_eq!(window.sorted(), expected);
    assert_eq!(window.measured(), 5, "a surface for each of them");
    assert!(window.outlined(theme::HOVER).is_empty());
    let node = window.outlined(theme::ACCENT)[0];
    let tints = window.filled.iter().filter(|(color, rect)| {
        let is_tint = color.a() < 255 && color.a() > 0 && color.r() > color.b();
        is_tint && node.contains_rect(*rect)
    });
    let areas: f32 = tints.clone().map(|(_, rect)| rect.area()).sum();
    assert_eq!(tints.count(), 5);
    // Both ends, both sides between them, and the gap between the children.
    assert_eq!(areas, 2.0 * 200.0 * 10.0 + 2.0 * 130.0 * 10.0 + 180.0 * 8.0);
    // A node that places its children freely has none.
    window.look_at("panel", 1.0);
    window.hover("panel", 0.9, 0.9);
    assert_eq!(window.measured(), 0);
    assert_eq!(window.sorted(), ["200", "300 × 160", "40"]);
}

#[test]
fn a_pointer_that_rests_costs_nothing() {
    let mut window = Window::open();
    let state = |window: &Window| {
        let tab = &window.tab;
        (tab.computes, tab.content, tab.latest_revision())
    };
    let before = state(&window);
    // Over nothing selected, over another node, and over the padding of the selected one.
    for (selected, under, across, down) in [
        (None, "leaf", 0.5, 0.5),
        (Some("panel"), "leaf", 0.5, 0.5),
        (Some("stack"), "stack", 0.9, 0.5),
    ] {
        window.look_at("panel", 1.0);
        window.tab.select(selected.map(str::to_owned));
        window.hover(under, across, down);
        let tests = window.tab.hit_tests();
        for _ in 0..3 {
            assert_eq!(window.pass(Vec::new()), Duration::MAX, "{selected:?}");
        }
        assert_eq!(window.tab.hit_tests(), tests, "{selected:?}");
        // The pointer on the same place again, as some mice say.
        window.pass(vec![Event::PointerMoved(window.over(under, across, down))]);
        assert_eq!(window.tab.hit_tests(), tests);
    }
    assert_eq!(state(&window), before);
    assert!(!window.tab.has_work() && window.tab.take_requests().is_empty());
    assert_eq!(window.tab.model.resolved_frames(), 0);
}

#[test]
fn what_is_written_stays_between_the_cards() {
    let mut window = Window::open();
    let free = free(&Window::cards());
    for zoom in [0.3, 1.0, 3.0] {
        for (selected, under, across, down) in [
            ("leaf", "panel", 0.9, 0.9),
            ("panel", "screen", 0.95, 0.3),
            ("stack", "stack", 0.95, 0.5),
        ] {
            window.look_at(selected, zoom);
            let at = window.over(under, across, down);
            if !free.contains(at) {
                continue;
            }
            window.hover(under, across, down);
            let is_label = |color: Color32| color == theme::MEASURE;
            let labels = window.filled.iter().filter(|(color, rect)| {
                is_label(*color) && rect.height() == 16.0 && rect.width() > 8.0
            });
            let labels: Vec<Rect> = labels.map(|(_, rect)| *rect).collect();
            assert!(!labels.is_empty(), "{selected} {under} {zoom}");
            for (index, label) in labels.iter().enumerate() {
                let is_beside = Window::cards().free.contains_rect(*label);
                assert!(is_beside, "{label:?} {selected} {zoom}");
                let mut others = labels[index + 1..].iter();
                assert!(!others.any(|other| other.intersects(*label)));
            }
        }
    }
}

#[test]
fn the_menu_names_what_is_under_the_pointer_and_an_id_that_was_copied_is_told() {
    let mut window = Window::open();
    window.tab.inspector_hidden = true;
    window.look_at("panel", 1.0);
    let at = window.over("leaf", 0.5, 0.5);
    window.point_at(at);
    window.press_with(PointerButton::Secondary, at, true);
    window.press_with(PointerButton::Secondary, at, false);
    window.settle();
    let menu = Rect::from_min_size(at, vec2(232.0, 300.0));
    let written = |window: &Window| {
        let texts = window.texts.iter().filter(|(text, rect)| {
            let is_icon = text.starts_with(|c| ('\u{e000}'..='\u{f8ff}').contains(&c));
            menu.contains_rect(*rect) && !is_icon
        });
        texts.cloned().collect::<Vec<_>>()
    };
    let texts = written(&window);
    let names: Vec<&str> = texts.iter().map(|(text, _)| text.as_str()).collect();
    let rows = ["leaf", "panel", "screen", "Copy link"];
    assert_eq!(names[names.len() - 8..][..4], rows, "{names:?}");
    assert_eq!(
        names[names.len() - 3..],
        ["Copy ID", "Export PNG", "Export SVG"]
    );
    assert!(window.outlined(theme::HOVER).is_empty(), "a menu is open");

    let row = texts[texts.len() - 3].1.center();
    window.point_at(row);
    window.press(row, true);
    window.press(row, false);
    window.pass(Vec::new());
    let is_told = |window: &Window| window.texts.iter().any(|(text, _)| text == "ID copied");
    assert!(is_told(&window) && !written(&window).iter().any(|(text, _)| text == "Copy ID"));
    for _ in 0..120 {
        window.pass(Vec::new());
    }
    assert!(!is_told(&window));
}

#[test]
fn without_dev_mode_there_are_the_outlines_alone() {
    let mut window = Window::open();
    window.state.dev_mode = DevMode(false);
    let outlines =
        |window: &Window| [theme::ACCENT, theme::HOVER].map(|color| window.outlined(color).len());
    // The pointer on nothing, on another node of the frame, and on the padding of the selected one.
    for (selected, under, across, down, expected) in [
        ("leaf", "screen", -0.01, 0.5, [1, 0]),
        ("leaf", "panel", 0.9, 0.9, [1, 1]),
        ("stack", "stack", 0.9, 0.5, [1, 0]),
    ] {
        window.look_at(selected, 1.0);
        window.point_at(window.over(under, across, down));
        assert_eq!(outlines(&window), expected, "{selected} {under}");
        assert!(window.on_board().is_empty(), "{:?}", window.on_board());
        assert_eq!((window.measured(), window.tints()), (0, 0));
        assert_eq!(window.pass(Vec::new()), Duration::MAX, "it rests");
    }
    assert!(!window.tab.looked_for_stack(), "nothing is looked up");

    // All of it is back at once.
    window.state.dev_mode = DevMode(true);
    window.settle();
    let expected = ["10", "10", "10", "10", "20", "200 × 150", "380", "8"];
    assert_eq!(window.sorted(), expected);
    assert_eq!((outlines(&window), window.tints()), ([1, 0], 5));
}

#[test]
fn the_note_beside_a_card_that_is_put_away_tells_what_was_copied_last() {
    let mut window = Window::open();
    window.tab.inspector_hidden = true;
    window.look_at("panel", 1.0);
    let at = window.over("leaf", 0.5, 0.5);
    window.point_at(at);
    window.press(at, true);
    window.press(at, false);
    let notes = |window: &Window| {
        let texts = window.texts.iter().map(|(text, _)| text.clone());
        texts
            .filter(|text| text.ends_with(" copied"))
            .collect::<Vec<_>>()
    };
    // All of it within the time for which one is shown.
    window.pass(vec![Event::Copy]);
    window.pass(Vec::new());
    assert_eq!(notes(&window), ["Link copied"]);
    window.press_with(PointerButton::Secondary, at, true);
    window.press_with(PointerButton::Secondary, at, false);
    window.pass(Vec::new());
    window.pass(Vec::new());
    let row = window.texts.iter().find(|(text, _)| text == "Copy ID");
    let row = row.expect("the menu").1.center();
    window.pass(vec![Event::PointerMoved(row)]);
    window.press(row, true);
    window.press(row, false);
    window.pass(Vec::new());
    assert_eq!(notes(&window), ["ID copied"]);
    window.pass(vec![Event::Copy]);
    window.pass(Vec::new());
    assert_eq!(notes(&window), ["Link copied"]);
}
