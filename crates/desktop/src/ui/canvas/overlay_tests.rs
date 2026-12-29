use super::*;
use crate::{
    board::Camera,
    service::Status,
    settings::Settings,
    tab::fixture::{self, node},
    ui::{self, layout, Shell, UiState},
};
use egui::{Event, Pos2, Shape};
use serde_json::json;
use std::time::Duration;

const WINDOW: Rect = Rect {
    min: Pos2::ZERO,
    max: pos2(1440.0, 900.0),
};

/// The whole shell around one tab, without a GPU: the board's labels and the inspector's rows.
struct Window {
    context: egui::Context,
    tab: Tab,
    state: UiState,
    time: f64,
    /// What was painted as text in the last pass, and where.
    texts: Vec<(String, Rect)>,
}

/// Of the symbol font.
fn is_icon(letter: char) -> bool {
    ('\u{e000}'..='\u{f8ff}').contains(&letter)
}

impl Window {
    fn open() -> Self {
        let paint = "#112233";
        let mut tab = fixture::tab(json!([
            node("home", None, "page", json!({})),
            node(
                "next",
                Some("home"),
                "frame",
                json!({"width":200,"height":600})
            ),
            node(
                "screen",
                Some("home"),
                "frame",
                json!({"width":390,"height":600})
            ),
            node(
                "panel",
                Some("screen"),
                "group",
                json!({"x":40,"y":200,"width":300,"height":160})
            ),
            node(
                "leaf",
                Some("panel"),
                "rectangle",
                json!({"x":12.5,"y":20.126,"width":80.333,"height":40,"fill":paint})
            ),
            node(
                "stack",
                Some("screen"),
                "frame",
                json!({"x":20,"y":380,"width":200,"height":150,
                "layout":{"mode":"column","padding":10,"gap":8}})
            ),
            node(
                "first",
                Some("stack"),
                "rectangle",
                json!({"width":60,"height":30,"fill":paint})
            ),
            node(
                "second",
                Some("stack"),
                "rectangle",
                json!({"x":5,"y":7,"width":60,"height":30,"fill":paint})
            ),
            node(
                "edge",
                Some("screen"),
                "rectangle",
                json!({"x":0,"y":100,"width":390,"height":50,"fill":paint})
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
                json!({"componentId":"part","x":250,"y":400})
            ),
            node("parts", None, "page", json!({})),
            node(
                "part",
                Some("parts"),
                "frame",
                json!({"component":{"name":"Part"},"width":100,"height":80})
            ),
            node(
                "dot",
                Some("part"),
                "rectangle",
                json!({"x":16,"y":8.25,"width":24,"height":20,"fill":paint})
            ),
        ]));
        fixture::load(&mut tab);
        assert_eq!(tab.frame_error("screen"), None);
        let context = egui::Context::default();
        ui::install(&context);
        let mut window = Self {
            context,
            tab,
            state: UiState::default(),
            time: 0.0,
            texts: Vec::new(),
        };
        window.settle();
        window
    }

    /// One pass; returns when egui wants the next one.
    fn pass(&mut self, events: Vec<Event>) -> Duration {
        self.time += 1.0 / 60.0;
        let input = egui::RawInput {
            screen_rect: Some(WINDOW),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut output = self.context.run_ui(input, |ui| {
            let shell = Shell {
                tabs: std::slice::from_mut(&mut self.tab),
                active: Some(0),
                projects: None,
                status: &Status::default(),
                running: true,
                problem: None,
                settings: &Settings::default(),
                opened: &Default::default(),
                state: &mut self.state,
                memory: None,
            };
            ui::build(ui, shell, &mut Vec::new());
        });
        // Nothing is painted here.
        output.textures_delta.clear();
        let texts = output.shapes.into_iter().filter_map(|shape| {
            let Shape::Text(text) = shape.shape else {
                return None;
            };
            let shown: String = text.galley.rows.iter().map(|row| row.text()).collect();
            Some((shown, text.visual_bounding_rect()))
        });
        self.texts = texts.collect();
        output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    /// Passes for as long as egui asks for them.
    fn settle(&mut self) {
        let mut passes = 0..200;
        while self.pass(Vec::new()) < Duration::from_secs(1) {
            assert!(passes.next().is_some(), "the window never rests");
        }
    }

    fn cards() -> Cards {
        let board = WINDOW
            .with_min_y(layout::TOP_BAR)
            .with_max_y(WINDOW.bottom() - layout::STATUS_BAR);
        layout::cards(board, true)
    }

    /// Selects `id` and looks at its middle.
    fn look_at(&mut self, id: &str, zoom: f64) {
        self.tab.select(Some(id.into()));
        let [x, y, width, height] = self.tab.shape(id).unwrap().rect;
        let middle = free(&Self::cards()).center();
        self.tab.camera = Camera {
            zoom,
            x: f64::from(middle.x) - (x + width / 2.0) * zoom,
            y: f64::from(middle.y - layout::TOP_BAR) - (y + height / 2.0) * zoom,
        };
        self.settle();
    }

    /// What is written on the board, besides the names of the frames and their icons.
    fn on_board(&self) -> Vec<&str> {
        let free = free(&Self::cards());
        let texts = self.texts.iter().filter(|(text, rect)| {
            let is_name = ["screen", "next"].contains(&text.as_str());
            free.contains(rect.center()) && !is_name && !text.starts_with(is_icon)
        });
        texts.map(|(text, _)| text.as_str()).collect()
    }

    /// X, Y, W and H under "Computed bounds" of the inspector.
    fn inspected(&self) -> [&str; 4] {
        let title = self
            .texts
            .iter()
            .find(|(text, _)| text == "Computed bounds");
        let top = title.expect("the section").1.top();
        ["X", "Y", "W", "H"].map(|name| {
            let is_name = |(text, rect): &&(String, Rect)| text == name && rect.top() > top;
            let (_, label) = self.texts.iter().find(is_name).expect("its name");
            let value = self.texts.iter().find(|(text, rect)| {
                let line = (rect.center().y - label.center().y).abs() < 4.0;
                line && text != name && (0.0..114.5).contains(&(rect.left() - label.left()))
            });
            value.expect("its value").0.as_str()
        })
    }
}

#[test]
fn the_board_has_the_numbers_of_the_inspector_at_every_zoom() {
    let mut window = Window::open();
    for (id, x, y) in [
        ("leaf", "52.5", "220.13"),
        ("first", "30", "390"),
        ("second", "30", "428"),
        ("edge", "0", "100"),
        ("out", "-24", "-30"),
        ("use", "250", "400"),
        ("use/dot", "266", "408.25"),
        ("screen", "0", "0"),
    ] {
        for zoom in [0.1, 1.0, 8.0] {
            window.look_at(id, zoom);
            let inspected = window.inspected();
            assert_eq!(inspected[..2], [x, y], "{id}");
            let [x, y, width, height] = inspected;
            let badge = format!("{width} × {height}");
            let distances = [y, x].into_iter().filter(|distance| *distance != "0");
            let mut expected: Vec<&str> = distances.chain([badge.as_str()]).collect();
            let mut written = window.on_board();
            expected.sort_unstable();
            written.sort_unstable();
            assert_eq!(written, expected, "{id} at {zoom}");
        }
    }
}

#[test]
fn measuring_loads_nothing_draws_no_board_and_lets_the_window_rest() {
    let mut window = Window::open();
    let state = |tab: &Tab| (tab.computes, tab.content, tab.latest_revision());
    let before = state(&window.tab);
    window.look_at("leaf", 1.0);
    // The pointer rests on the node, and then on its badge.
    for id in ["leaf", "out"] {
        window.look_at(id, 1.0);
        let camera = window.tab.camera;
        let at = |text: &str| window.texts.iter().find(|(shown, _)| shown == text);
        let badge = at("80.33 × 40").or_else(|| at("100 × 60")).unwrap().1;
        for pointer in [badge.center() - vec2(0.0, 30.0), badge.center()] {
            window.pass(vec![Event::PointerMoved(pointer)]);
            window.settle();
            assert_eq!(window.pass(Vec::new()), Duration::MAX);
        }
        assert_eq!(window.tab.camera, camera);
    }
    assert_eq!(state(&window.tab), before);
    assert!(!window.tab.has_work() && window.tab.take_requests().is_empty());
}

#[test]
fn a_node_that_is_not_drawn_has_no_marks() {
    let mut window = Window::open();
    window.look_at("leaf", 1.0);
    fixture::receive(
        &mut window.tab,
        2,
        json!([
            node("home", None, "page", json!({})),
            node(
                "screen",
                Some("home"),
                "frame",
                json!({"width":390,"height":600})
            ),
            node(
                "leaf",
                Some("screen"),
                "rectangle",
                json!({"x":40,"y":200,"width":80,"height":40,"visible":false})
            ),
        ]),
    );
    fixture::load(&mut window.tab);
    window.settle();
    assert_eq!(window.tab.selection(), Some("leaf"));
    assert!(window.on_board().is_empty(), "{:?}", window.on_board());
}
