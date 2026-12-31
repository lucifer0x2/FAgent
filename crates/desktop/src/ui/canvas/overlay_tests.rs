use super::{super::LABEL_TEXT, *};
use crate::{
    board::Camera,
    service::Status,
    settings::Settings,
    tab::fixture::{self, node},
    ui::{self, layout, Shell, UiState},
};
use egui::{epaint::ColorMode, pos2, Event, Pos2, Shape};
use serde_json::json;
use std::time::Duration;

const WINDOW: Rect = Rect {
    min: Pos2::ZERO,
    max: pos2(1440.0, 900.0),
};

/// The whole shell around one tab, without a GPU: the board's labels and the inspector's rows.
pub struct Window {
    context: egui::Context,
    pub tab: Tab,
    pub state: UiState,
    time: f64,
    /// What was painted as text in the last pass, and where.
    pub texts: Vec<(String, Rect)>,
    /// Those with a surface of their own, and that.
    tags: Vec<(String, Rect)>,
    /// Closed lines with four corners that are neither level nor upright.
    turned: usize,
    /// The outlines of boxes, level or turned, with their color.
    pub lined: Vec<(Color32, Rect)>,
    /// The boxes filled with a color, level or turned.
    pub filled: Vec<(Color32, Rect)>,
}

/// Of the symbol font.
fn is_icon(letter: char) -> bool {
    ('\u{e000}'..='\u{f8ff}').contains(&letter)
}

impl Window {
    pub fn open() -> Self {
        let paint = "#112233";
        let window = Self::of(json!([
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
        assert_eq!(window.tab.frame_error("screen"), None);
        window
    }

    pub fn of(nodes: serde_json::Value) -> Self {
        let mut tab = fixture::tab(nodes);
        fixture::load(&mut tab);
        let context = egui::Context::default();
        ui::install(&context);
        let mut window = Self {
            context,
            tab,
            state: UiState::default(),
            time: 0.0,
            texts: Vec::new(),
            tags: Vec::new(),
            turned: 0,
            lined: Vec::new(),
            filled: Vec::new(),
        };
        window.settle();
        window
    }

    /// One pass; returns when egui wants the next one.
    pub fn pass(&mut self, events: Vec<Event>) -> Duration {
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
                agents: &crate::agents::Agents::unavailable(""),
                opened: &Default::default(),
                state: &mut self.state,
                memory: None,
            };
            ui::build(ui, shell, &mut Vec::new());
        });
        // Nothing is painted here.
        output.textures_delta.clear();
        self.texts.clear();
        self.tags.clear();
        self.turned = 0;
        self.lined.clear();
        self.filled.clear();
        let mut under = None;
        for shape in output.shapes {
            let surface = under.take();
            match shape.shape {
                Shape::Text(text) => {
                    let shown: String = text.galley.rows.iter().map(|row| row.text()).collect();
                    let tag = surface.map(|rect| (shown.clone(), rect));
                    self.tags.extend(tag);
                    self.texts.push((shown, text.visual_bounding_rect()));
                }
                Shape::Rect(shape) if shape.fill != Color32::TRANSPARENT => {
                    under = Some(shape.rect);
                    self.filled.push((shape.fill, shape.rect));
                }
                Shape::Rect(shape) => self.lined.push((shape.stroke.color, shape.rect)),
                Shape::Path(path) if path.closed && path.fill != Color32::TRANSPARENT => {
                    self.filled
                        .push((path.fill, Rect::from_points(&path.points)));
                }
                Shape::Path(path) if path.closed && path.points.len() == 4 => {
                    let sides = path.points.windows(2).map(|side| side[1] - side[0]);
                    let is_askew = |side: Vec2| side.x.abs() > 1.0 && side.y.abs() > 1.0;
                    self.turned += usize::from(sides.into_iter().all(is_askew));
                    if let ColorMode::Solid(color) = path.stroke.color {
                        self.lined.push((color, Rect::from_points(&path.points)));
                    }
                }
                _ => {}
            }
        }
        output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    /// Passes for as long as egui asks for them.
    pub fn settle(&mut self) {
        let mut passes = 0..200;
        while self.pass(Vec::new()) < Duration::from_secs(1) {
            assert!(passes.next().is_some(), "the window never rests");
        }
    }

    pub fn cards() -> Cards {
        let board = WINDOW
            .with_min_y(layout::TOP_BAR)
            .with_max_y(WINDOW.bottom() - layout::STATUS_BAR);
        layout::cards(board, true)
    }

    /// Selects `id` and looks at its middle.
    pub fn look_at(&mut self, id: &str, zoom: f64) {
        self.look_from(id, zoom, free(&Self::cards()).center());
    }

    /// Selects `id` and has it around the point `middle` of the window.
    fn look_from(&mut self, id: &str, zoom: f64, middle: Pos2) {
        self.tab.select(Some(id.into()));
        let [x, y, width, height] = self.tab.shape(id).unwrap().rect;
        self.tab.camera = Camera {
            zoom,
            x: f64::from(middle.x) - (x + width / 2.0) * zoom,
            y: f64::from(middle.y - layout::TOP_BAR) - (y + height / 2.0) * zoom,
        };
        self.settle();
    }

    /// What is written on the board, besides the names of the frames and their icons.
    pub fn on_board(&self) -> Vec<&str> {
        let free = free(&Self::cards());
        let texts = self.texts.iter().filter(|(text, rect)| {
            let is_name = ["screen", "next"].contains(&text.as_str());
            free.contains(rect.center()) && !is_name && !text.starts_with(is_icon)
        });
        texts.map(|(text, _)| text.as_str()).collect()
    }

    /// The surfaces of these labels on the board, none of which touches another.
    fn apart<const N: usize>(&self, labels: [&str; N]) -> [Rect; N] {
        let free = Self::cards().free;
        let places = labels.map(|label| {
            let is_label =
                |(text, rect): &&(String, Rect)| text == label && free.contains_rect(*rect);
            let tag = self.tags.iter().find(is_label);
            tag.unwrap_or_else(|| panic!("no {label}: {:?}", self.on_board()))
                .1
        });
        for (index, place) in places.iter().enumerate() {
            let others = &places[index + 1..];
            assert!(
                !others.iter().any(|other| other.intersects(*place)),
                "{places:?}"
            );
        }
        places
    }

    /// The outlines of turned nodes on show.
    pub fn outlines(&self) -> usize {
        self.turned
    }

    /// X, Y, W and H under "Computed bounds" of the inspector.
    pub fn inspected(&self) -> [&str; 4] {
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

/// A screen as large as a phone's with small nodes at some places in it.
fn phone() -> Window {
    let part = |id: &str, [x, y, width, height]: [u32; 4]| {
        let look = json!({"x":x,"y":y,"width":width,"height":height,"fill":"#112233"});
        node(id, Some("screen"), "rectangle", look)
    };
    let name = "Product details, reviews and delivery";
    Window::of(json!([
        node("home", None, "page", json!({})),
        node(
            "screen",
            Some("home"),
            "frame",
            json!({"name":name,"width":390,"height":844})
        ),
        node(
            "beside",
            Some("home"),
            "frame",
            json!({"name":"Cart","width":390,"height":844})
        ),
        part("icon", [48, 300, 24, 24]),
        part("mark", [30, 12, 10, 10]),
        part("bar", [16, 8, 80, 40]),
        part("divider", [16, 300, 358, 1]),
    ]))
}

#[test]
fn the_labels_of_a_small_node_do_not_cover_each_other() {
    let mut window = phone();
    window.look_at("icon", 0.1);
    let [_, left, _] = window.apart(["300", "48", "24 × 24"]);
    let node = free(&Window::cards()).center();
    assert!(left.right() < node.x, "on the side of its line");

    // Right beside the layers card there is no place on that side.
    for from_card in [8.0, 12.0, 16.0, 24.0, 40.0] {
        let middle = pos2(Window::cards().free.left() + from_card, 400.0);
        window.look_from("mark", 1.0, middle);
        // With its outline.
        let node = Rect::from_center_size(middle, vec2(11.0, 11.0));
        for label in window.apart(["12", "30", "10 × 10"]) {
            assert!(!label.intersects(node), "{label:?} {from_card}");
        }
    }
}

#[test]
fn the_badge_covers_no_label_where_the_board_ends() {
    let mut window = phone();
    let end = free(&Window::cards()).bottom();
    for seen in [4.0, 8.0, 12.0, 20.0, 40.0] {
        // So much of the node is above the zoom controls, and left of them.
        window.look_from("bar", 1.0, pos2(500.0, end - 6.0 - seen + 20.0));
        window.apart(["8", "80 × 40"]);
    }
    // The name of a frame at such a place stays readable.
    for zoom in [0.34, 0.5, 0.78] {
        let middle = end - 11.0 + 844.0 * zoom as f32 / 2.0;
        window.look_from("screen", zoom, pos2(710.0, middle));
        let [badge] = window.apart(["390 × 844"]);
        let is_covered =
            |(text, rect): &(String, Rect)| text.starts_with("Product") && rect.intersects(badge);
        assert!(!window.texts.iter().any(is_covered), "{zoom}");
    }
}

#[test]
fn a_thin_node_at_the_top_of_the_zoom_controls_has_a_badge() {
    let mut window = phone();
    let end = free(&Window::cards()).bottom();
    for over in [-8.0, -5.0, -1.0] {
        window.look_from("divider", 1.0, pos2(710.0, end + over));
        window.apart(["300", "16", "358 × 1"]);
    }
    // Lower than that it is seen only left of the controls.
    window.look_from("divider", 1.0, pos2(500.0, end + 4.0));
    window.apart(["300", "16", "358 × 1"]);
}

#[test]
fn the_names_to_keep_off_are_where_they_are_painted() {
    let mut window = phone();
    let canvas = WINDOW
        .with_min_y(layout::TOP_BAR)
        .with_max_y(WINDOW.bottom() - layout::STATUS_BAR);
    // Where neither is over a side card, whose rows have the names too.
    let free = Window::cards().free;
    // The first zoom has no room for a name; at the next ones it is cut, and nearer to its frame.
    for (zoom, count) in [(0.1, 0), (0.3, 2), (0.45, 2), (1.0, 2), (3.0, 1)] {
        let middle = vec2(227.0, 422.0) * zoom as f32;
        window.look_from("screen", zoom, pos2(710.0, 300.0) + middle);
        let mut names = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(WINDOW),
            time: Some(window.time),
            ..Default::default()
        };
        let mut output = window.context.run_ui(input, |ui| {
            names = super::names(ui, canvas, &window.tab);
        });
        output.textures_delta.clear();
        names.retain(|name| free.intersects(*name));
        let painted = window.texts.iter().filter(|(text, rect)| {
            free.intersects(*rect) && (text.starts_with("Prod") || text == "Cart")
        });
        let painted: Vec<_> = painted.collect();
        assert_eq!(
            (painted.len(), names.len()),
            (count, count),
            "{zoom}: {painted:?} {names:?}"
        );
        for ((text, rect), name) in painted.into_iter().zip(names) {
            let line = name.with_min_x(name.left() + LABEL_TEXT);
            let place = format!("{text} at {zoom}: {rect:?} {name:?}");
            assert!(line.expand(1.0).contains_rect(*rect), "{place}");
            assert!(line.right() - rect.right() < 12.0, "{place}");
            assert!((line.center().y - rect.center().y).abs() < 2.0, "{place}");
        }
    }
}

/// The outline of a turned node goes along its sides, and the distances are those of what is seen: the box
/// around it. Its size is the one it was given.
#[test]
fn a_turned_node_is_measured_where_it_is_seen() {
    let paint = "#112233";
    let turned = |props: serde_json::Value| {
        let mut all = json!({"x":100,"y":200,"width":80,"height":40,"fill":paint});
        let props = props.as_object().unwrap().clone();
        all.as_object_mut().unwrap().extend(props);
        Window::of(json!([
            node("home", None, "page", json!({})),
            node(
                "screen",
                Some("home"),
                "frame",
                json!({"width":390,"height":600})
            ),
            node("card", Some("screen"), "frame", all),
            node(
                "dot",
                Some("card"),
                "rectangle",
                json!({"width":10,"height":10,"fill":paint})
            ),
        ]))
    };
    let mut window = turned(json!({"rotate":90}));
    window.look_at("card", 1.0);
    let shape = window.tab.shape("card").unwrap();
    let [x, y, width, height] = shape.rect;
    // Its middle stays at 140, 220.
    let frame = window.tab.shape("screen").unwrap();
    assert_eq!([x - frame.rect[0], y - frame.rect[1]], [120.0, 180.0]);
    assert_eq!([width, height], [40.0, 80.0]);
    assert_eq!(window.inspected(), ["100", "200", "80", "40"]);
    let mut written = window.on_board();
    written.sort_unstable();
    assert_eq!(written, ["120", "180", "80 × 40"]);
    // The camera goes to what is seen of it.
    window.tab.select(None);
    window.tab.camera.x += 5000.0;
    window.tab.reveal("card");
    window.settle();
    let (px, py) = (window.tab.camera).canvas(x + width / 2.0, y + height / 2.0);
    let middle = pos2(px as f32, py as f32 + layout::TOP_BAR);
    let free = free(&Window::cards());
    assert!(
        middle.distance(free.center()) < 40.0,
        "{middle:?} in {free:?}"
    );

    // What is in it is turned with it: at its top left corner, which is at the top right now.
    window.look_at("dot", 1.0);
    let dot = window.tab.shape("dot").unwrap();
    assert_eq!(
        [dot.rect[0] - frame.rect[0], dot.rect[1] - frame.rect[1]],
        [150.0, 180.0]
    );
    assert!(dot.quad.is_some());

    // A click finds it there, and nothing where layout has it.
    let click = |window: &mut Window, x: f64, y: f64| {
        let (px, py) = window
            .tab
            .camera
            .canvas(frame.rect[0] + x, frame.rect[1] + y);
        window.tab.select_at(px, py);
        window.tab.selection().map(str::to_owned)
    };
    assert_eq!(click(&mut window, 130.0, 250.0).as_deref(), Some("card"));
    assert_eq!(click(&mut window, 105.0, 220.0).as_deref(), Some("screen"));

    // Its outline has four corners, none of them on the box around it.
    let mut window = turned(json!({"rotate":45}));
    window.look_at("card", 1.0);
    let quad = window.tab.shape("card").unwrap().quad.unwrap();
    let sides = (0..4).map(|k| {
        let ([ax, ay], [bx, by]) = (quad[k], quad[(k + 1) % 4]);
        (ax - bx).hypot(ay - by).round()
    });
    assert_eq!(sides.collect::<Vec<_>>(), [80.0, 40.0, 80.0, 40.0]);
    assert_eq!(window.outlines(), 1);
}
