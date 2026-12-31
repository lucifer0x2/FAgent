use super::{vector::long_path, *};
use crate::{
    board::Document,
    service::Status,
    settings::Settings,
    tab::fixture::{self, node},
    ui::{layout, UiState},
};
use egui::{Event, Key, Modifiers, PointerButton, RawInput, Shape};
use serde_json::json;

const ROUND: &str = "Radius/extra large card on a raised surface";
const PAPER: &str = "Surface/raised card on warm and slightly yellow paper";

/// The card on its own, beside a tab with a frame `card` and a rectangle `sky` in it.
struct Window {
    context: egui::Context,
    tab: Tab,
    state: UiState,
    actions: Vec<Action>,
    /// What was painted as text in the last pass, and where.
    texts: Vec<(String, Rect)>,
    /// What a screen reader gets: names and places.
    named: Vec<(String, Rect)>,
    time: f64,
    height: f32,
    /// The last pass asked for another one at once.
    wants_more: bool,
}

impl Window {
    fn open(selected: &str) -> Self {
        let color = |id: &str, name: &str, value: &str| json!({"id":id,"name":name,"type":"color","value":{"default":value,"themes":{}}});
        let json = json!({
            "schemaVersion":4,"projectId":"p","slug":"p","name":"P","revision":1,
            "nodes":[
                node("home", None, "page", json!({})),
                node("card", Some("home"), "frame", json!({"width":342,"height":200,
                    "radius":{"tokenId":"round"},"fill":{"tokenId":"paper"},
                    "stroke":[{"color":{"tokenId":"edge"},"width":2},
                        {"color":["#112233","#22334480","#334455","#445566"],"align":"outside",
                         "width":[1000.25,2000.5,3000.75,4000.25]}],
                    "animations":[{"name":"fade-in","duration":300,
                        "keyframes":[{"opacity":0,"fill":"#fff0"},{"opacity":1}]}]})),
                node("sky", Some("card"), "rectangle", json!({"x":24.126,"y":16,
                    "width":294,"height":90,"fill":{"styleId":"dusk"},
                    "stroke":{"color":"#11223380","width":1}})),
                node("use", Some("home"), "instance", json!({"componentId":"part","width":80,"height":40,
                    "overrides":{"part-label":{"text":"Weekly"}}})),
                node("parts", None, "page", json!({})),
                node("part", Some("parts"), "frame", json!({"component":{"name":"Chip"},
                    "width":80,"height":40})),
                node("part-label", Some("part"), "text", json!({"text":"Daily"})),
                node("bar", Some("home"), "frame", json!({"width":80,"height":40})),
                node("look", Some("bar"), "instance", json!({"componentId":"search",
                    "stroke":{"color":{"tokenId":"edge"}}})),
                node("flag", Some("bar"), "vector", json!({"path":[{"d":"M4 2h2v20H4z"},
                    {"d":"M6 3h14v10H6z","fill":{"tokenId":"paper"},"opacity":0.4}]})),
                node("icons", Some("parts"), "frame", json!({"width":80,"height":40})),
                node("search", Some("icons"), "vector", json!({"component":{"name":"Search"},
                    "path":long_path(),"stroke":{"color":"#17324d","width":2}})),
            ],
            "tokens":[color("paper", PAPER, "#fffaf0"), color("edge", "Edge", "#17324d66"),
                {"id":"round","name":ROUND,"type":"dimension","value":{"default":28,"themes":{}}}],
            "styles":[{"id":"dusk","name":"Dusk","kind":"fill","value":{"type":"linear","angle":90,
                "stops":[[0,"#e9a15f"],[1,{"tokenId":"edge"}]]}}],
            "assets":[],"fonts":[],
            "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"}
        })
        .to_string();
        let mut tab = Tab::new("p".into(), "P".into());
        tab.receive(Arc::new(Document::parse(&json).unwrap()));
        fixture::load(&mut tab);
        assert_eq!(tab.frame_error("card"), None);
        tab.select(Some(selected.into()));
        Self::around(tab)
    }

    /// The card beside `tab`, which has a selection.
    fn around(tab: Tab) -> Self {
        let context = egui::Context::default();
        crate::ui::install(&context);
        context.enable_accesskit();
        let mut window = Self {
            context,
            tab,
            state: UiState::default(),
            actions: Vec::new(),
            texts: Vec::new(),
            named: Vec::new(),
            time: 0.0,
            height: 1100.0,
            wants_more: false,
        };
        window.pass(0.1, Vec::new());
        window.pass(0.1, Vec::new());
        window
    }

    /// One pass, `after` seconds later.
    fn pass(&mut self, after: f64, events: Vec<Event>) {
        self.time += after;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1440.0, self.height));
        let input = RawInput {
            screen_rect: Some(screen),
            time: Some(self.time),
            events,
            ..RawInput::default()
        };
        let cards = layout::cards(screen, !self.tab.inspector_hidden);
        let mut output = self.context.run_ui(input, |ui| {
            let mut shell = Shell {
                tabs: std::slice::from_mut(&mut self.tab),
                active: Some(0),
                projects: None,
                opened: &Default::default(),
                status: &Status::default(),
                running: true,
                problem: None,
                settings: &Settings::default(),
                agents: &crate::agents::Agents::unavailable(""),
                state: &mut self.state,
                memory: None,
            };
            show(ui, &cards, 0, &mut shell, &mut self.actions);
        });
        output.textures_delta.clear();
        let viewport = &output.viewport_output[&egui::ViewportId::ROOT];
        self.wants_more = viewport.repaint_delay.is_zero();
        let texts = output.shapes.into_iter().filter_map(|shape| {
            let Shape::Text(text) = shape.shape else {
                return None;
            };
            let text_shown: String = text.galley.rows.iter().map(|row| row.text()).collect();
            Some((text_shown, text.visual_bounding_rect()))
        });
        self.texts = texts.collect();
        let tree = output.platform_output.accesskit_update.unwrap();
        let named = tree.nodes.iter().filter_map(|(_, node)| {
            let at = node.bounds()?;
            let (min, max) = ((at.x0, at.y0), (at.x1, at.y1));
            let rect = Rect::from_min_max(
                pos2(min.0 as f32, min.1 as f32),
                pos2(max.0 as f32, max.1 as f32),
            );
            Some((node.label()?.to_owned(), rect))
        });
        self.named = named.collect();
    }

    /// Clicks the control whose name starts with `name`; returns what it copied.
    fn click(&mut self, name: &str) -> String {
        self.press_on(name);
        self.copied()
    }

    fn press_on(&mut self, name: &str) {
        let found = self.named.iter().find(|(label, _)| label.starts_with(name));
        let Some((_, rect)) = found else {
            panic!("no {name:?} in {:?}", self.named)
        };
        // Not in the middle: the whole row reacts.
        let pos = pos2(rect.left() + 3.0, rect.center().y);
        self.pass(0.1, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let button = PointerButton::Primary;
            let modifiers = Modifiers::NONE;
            self.pass(
                0.1,
                vec![Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                }],
            );
        }
        self.pass(0.1, vec![Event::PointerGone]);
    }

    /// The text of the one action so far.
    fn copied(&mut self) -> String {
        match std::mem::take(&mut self.actions).as_slice() {
            [Action::Copy(text)] => text.clone(),
            other => panic!("{} actions", other.len()),
        }
    }

    fn press(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            let event = Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            };
            self.pass(0.05, vec![event]);
        }
        while self.wants_more {
            self.pass(0.05, Vec::new());
        }
    }

    /// The name of what has the keyboard.
    fn focused(&self) -> &str {
        let id = self.context.memory(|memory| memory.focused());
        let rect = id.and_then(|id| self.context.read_response(id)).unwrap();
        let mut named = self.named.iter();
        let found = named.find(|(_, place)| place.center().distance(rect.rect.center()) < 0.5);
        found.map_or("", |(name, _)| name)
    }

    fn shows(&self, text: &str) -> bool {
        self.texts.iter().any(|(shown, _)| shown == text)
    }
}

#[test]
fn the_component_of_an_instance_is_a_link_to_it() {
    let mut card = Window::open("use");
    assert!(card.shows("Instance of ") && card.shows("Chip"));
    assert_eq!(card.click("Copy Text: Weekly"), "Weekly");
    assert!(
        !card.shows("More properties"),
        "its ID and its JSON are nowhere"
    );
    card.press_on("Go to component Chip");
    assert!(card.actions.is_empty());
    assert_eq!(card.tab.page().unwrap().id, "parts");
    assert_eq!(card.tab.selection(), Some("part"));
    assert_eq!(card.tab.focused(), Some("part"));
}

#[test]
fn the_link_of_an_icon_leads_into_the_frame_that_holds_it() {
    let mut card = Window::open("look");
    assert!(card.shows("Instance of ") && card.shows("Search"));
    assert_eq!(card.click("Copy Stroke: Edge"), "#17324D66");
    card.press_on("Go to component Search");
    assert_eq!(card.tab.page().unwrap().id, "parts");
    assert_eq!(card.tab.selection(), Some("search"));
    assert_eq!(card.tab.focused(), Some("search"));
    fixture::load(&mut card.tab);
    assert_eq!(card.tab.frame_error("icons"), None);
    assert_eq!(card.tab.selected_bounds().unwrap().width, 24.0);
    assert!(card.shows("Component"));
    // The layers open down to it.
    let row = card.tab.reveal_layer().unwrap();
    assert_eq!(card.tab.layers.rows()[row].id, "search");
}

#[test]
fn the_scene_source_is_the_frame_the_numbers_are_from() {
    let frame = |id: &str| node(id, Some("home"), "frame", json!({"width":300,"height":200}));
    let photo = |id: &str, parent: &str| {
        let look = json!({"assetId":"photo","width":30,"height":20});
        node(id, Some(parent), "image", look)
    };
    let leaf = |parent: &str, x: u32| {
        let look = json!({"x":x,"y":8,"width":80,"height":40,"fill":"#112233"});
        node("leaf", Some(parent), "rectangle", look)
    };
    let home = node("home", None, "page", json!({}));
    let mut tab = fixture::tab(json!([home, frame("old"), leaf("old", 24)]));
    fixture::load(&mut tab);
    tab.select(Some("leaf".into()));
    // It goes to a frame that is not computed yet, and the one it leaves is not either.
    let nodes = json!([
        home,
        frame("old"),
        photo("a", "old"),
        frame("new"),
        photo("b", "new"),
        leaf("new", 100)
    ]);
    fixture::receive(&mut tab, 2, nodes);
    while tab.has_work() {
        fixture::step(&mut tab);
    }
    assert!(tab.model.frame("new").is_none());
    let card = Window::around(tab);
    assert!(card.shows("Computed bounds") && card.shows("24"));
    assert!(card.shows("Scene source") && card.shows("Revision") && card.shows("1"));
}

#[test]
fn a_path_is_copied_whole_and_never_laid_out_whole() {
    let mut card = Window::open("search");
    assert!(card.shows("16384 characters"));
    assert_eq!(card.click("Copy Path, 16384 characters"), long_path());
    assert!(card.shows("Copied") && !card.shows("16384 characters"));
    let longest = card.texts.iter().map(|(text, _)| text.len()).max();
    assert!(longest.unwrap() < 250, "{longest:?}");
    let longest = card.named.iter().map(|(name, _)| name.len()).max();
    assert!(longest.unwrap() < 250, "{longest:?}");

    let mut card = Window::open("flag");
    assert_eq!(card.click("Copy Path 1: M4 2h2v20H4z"), "M4 2h2v20H4z");
    let second = format!("Copy Path 2: {PAPER} 40%");
    assert_eq!(card.click(&second), "M6 3h14v10H6z");
    // Its tooltip says what a click copies, after a moment.
    let place = card.named.iter().find(|(name, _)| *name == second);
    let over = place.unwrap().1.center();
    card.pass(0.1, vec![Event::PointerMoved(over)]);
    card.pass(2.0, Vec::new());
    card.pass(0.1, Vec::new());
    let mut texts = card.texts.iter();
    let tip = texts.find(|(text, _)| text.ends_with("Click to copy the path data"));
    let tip = &tip.unwrap_or_else(|| panic!("{:?}", card.texts)).0;
    assert!(tip.contains("Opacity: 40%"), "{tip}");
}

#[test]
fn a_link_is_copied_without_a_server_by_button_and_by_key() {
    let link = "http://127.0.0.1:3847/?project=p&page=home&frame=card&node=sky";
    let mut card = Window::open("sky");
    assert_eq!(card.click("Copy link"), link);
    assert!(card.shows("Copied"));
    card.pass(2.0, Vec::new());
    assert!(!card.shows("Copied"));

    card.pass(0.1, vec![Event::Copy]);
    assert_eq!(card.copied(), link);
    card.pass(0.1, Vec::new());
    assert!(card.shows("Copied"));

    // With the card put away, a note beside its button says it.
    card.tab.inspector_hidden = true;
    card.pass(2.0, Vec::new());
    assert!(!card.shows("Link copied"));
    card.pass(0.1, vec![Event::Copy]);
    assert_eq!(card.copied(), link);
    assert!(card.shows("Link copied"));

    card.tab.select(None);
    card.pass(0.1, vec![Event::Copy]);
    assert!(card.actions.is_empty(), "nothing is selected");
}

#[test]
fn a_click_copies_the_whole_value_of_a_row() {
    let mut card = Window::open("card");
    let widths = "1000.25, 2000.5, 3000.75, 4000.25 px";
    for cut in [widths, ROUND, PAPER] {
        assert!(!card.shows(cut), "{cut}");
    }
    for (row, copied) in [
        ("Copy Width: 342 px", "342 px"),
        ("Copy Width: 1000", widths),
        // A token shows its name and copies its value.
        (&*format!("Copy Corner radius: {ROUND} (28 px)"), "28 px"),
        (&*format!("Copy Fill: {PAPER} (#FFFAF0) 100%"), "#FFFAF0"),
        ("Copy Stroke 1: Edge (#17324D66) 40%", "#17324D66"),
        ("Copy Stroke 2", "#112233, #22334480, #334455, #445566"),
        ("Copy H: 200", "200"),
        ("Copy animation name: Fade in (fade-in), On load", "fade-in"),
        ("Copy Duration", "300 ms"),
        ("Copy Opacity: 0% to 100%", "0% → 100%"),
        ("Copy Revision", "1"),
        ("Copy Coordinates", "frame-local"),
    ] {
        assert_eq!(card.click(row), copied, "{row}");
    }
    let mut sky = Window::open("sky");
    for (row, copied) in [
        (
            "Copy Fill: Dusk",
            "Linear gradient 90°: 0% #E9A15F, 100% #17324D66",
        ),
        ("Copy Stroke: #11223380 50%", "#11223380"),
        ("Copy X: 24.13", "24.13"),
        ("Copy Y", "16"),
        ("Copy W: ", "294"),
    ] {
        assert_eq!(sky.click(row), copied, "{row}");
    }
}

#[test]
fn a_row_says_copied_for_a_moment_and_nothing_moves() {
    let mut window = Window::open("card");
    let before = window.texts.clone();
    window.click("Copy Width: 342 px");
    let changed = |window: &Window| -> Vec<(String, String)> {
        let pairs = before.iter().zip(&window.texts);
        assert_eq!(window.texts.len(), before.len());
        pairs
            .filter(|(old, new)| old != new)
            .map(|(old, new)| (old.0.clone(), new.0.clone()))
            .collect()
    };
    assert_eq!(changed(&window), [("342 px".into(), "Copied".into())]);
    window.pass(2.0, Vec::new());
    assert_eq!(changed(&window), []);

    // Another node's row in the same place says nothing.
    window.click("Copy Width: 342 px");
    window.tab.select(Some("sky".into()));
    window.pass(0.1, Vec::new());
    assert!(window.shows("294 px") && !window.shows("Copied"));
}

#[test]
fn the_rows_are_one_stop_for_the_tab_key_and_the_arrows_walk_them() {
    let mut window = Window::open("card");
    let plain = Modifiers::NONE;
    let mut stops = Vec::new();
    for _ in 0..7 {
        window.press(Key::Tab, plain);
        stops.push(window.focused().to_owned());
    }
    let expected = [
        "Hide inspector",
        "Copy ID card",
        "Copy link",
        "Export PNG",
        "Export SVG",
        "Copy Width: 342 px",
        "Animations",
    ];
    assert_eq!(stops, expected);

    window.press(Key::Tab, Modifiers::SHIFT);
    window.press(Key::ArrowUp, plain);
    assert_eq!(window.focused(), "Copy Width: 342 px", "the first row");
    window.press(Key::ArrowDown, plain);
    assert_eq!(window.focused(), "Copy Height: 200 px");
    window.press(Key::Enter, plain);
    assert_eq!(window.copied(), "200 px");
    // The Tab key comes back to the row it left.
    window.press(Key::Tab, plain);
    assert_eq!(window.focused(), "Animations");
    window.press(Key::Tab, Modifiers::SHIFT);
    window.press(Key::Space, plain);
    assert_eq!(window.copied(), "200 px");

    // Another node starts at its first row.
    window.tab.select(Some("sky".into()));
    window.pass(0.1, Vec::new());
    for _ in 0..6 {
        window.press(Key::Tab, plain);
    }
    assert_eq!(window.focused(), "Copy Width: 294 px");
}

#[test]
fn a_long_paint_name_takes_the_room_before_its_swatch() {
    let window = Window::open("card");
    let find = |start: &str| {
        let mut texts = window.texts.iter();
        texts.find(|(text, _)| text.starts_with(start)).unwrap().1
    };
    let (fill, long, percent) = (find("Fill"), find("Surface/"), find("100%"));
    assert!(long.left() - fill.right() < 12.0 + 26.0 + 2.0, "{long}");
    assert!(percent.left() - long.right() < 16.0, "{long} {percent}");
    let short = find("Edge");
    assert_eq!(short.left().round(), fill.left().round() + 128.0);
}

#[test]
fn every_tab_keeps_its_own_inspector() {
    let mut window = Window::open("card");
    let mut other = fixture::named(
        "q",
        "Q",
        json!([
            node("home", None, "page", json!({})),
            node(
                "tall",
                Some("home"),
                "frame",
                json!({"width":10,"height":10})
            )
        ]),
    );
    fixture::load(&mut other);
    other.select(Some("tall".into()));

    window.height = 600.0;
    window.pass(0.1, vec![Event::PointerMoved(pos2(1300.0, 400.0))]);
    let place = |window: &Window| {
        let row = window.named.iter().find(|(name, _)| name == "Copy ID card");
        row.unwrap().1.top()
    };
    let top = place(&window);
    window.pass(
        0.1,
        vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -5.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Trackpad,
            modifiers: Modifiers::NONE,
        }],
    );
    window.pass(0.1, Vec::new());
    let scrolled = place(&window);
    assert_eq!(scrolled, top - 5.0);
    std::mem::swap(&mut window.tab, &mut other);
    window.pass(0.1, Vec::new());
    window.press_on("Hide inspector");
    std::mem::swap(&mut window.tab, &mut other);
    window.pass(0.1, Vec::new());
    window.pass(0.1, Vec::new());
    assert_eq!(place(&window), scrolled);
    assert!(other.inspector_hidden && !window.tab.inspector_hidden);
}

/// A page with a frame `screen` that holds `inside`, and a component `chip` that holds `parts`.
fn with_component(inside: serde_json::Value, parts: serde_json::Value) -> serde_json::Value {
    let mut nodes = vec![
        node("home", None, "page", json!({})),
        node(
            "screen",
            Some("home"),
            "frame",
            json!({"width":300,"height":200}),
        ),
        node("chips", None, "page", json!({})),
        node(
            "chip",
            Some("chips"),
            "frame",
            json!({"component":{"name":"Chip"},"width":80,"height":40}),
        ),
    ];
    nodes.extend(inside.as_array().unwrap().clone());
    nodes.extend(parts.as_array().unwrap().clone());
    json!(nodes)
}

fn use_of(overrides: serde_json::Value) -> serde_json::Value {
    node(
        "use",
        Some("screen"),
        "instance",
        json!({"componentId":"chip","width":80,"height":40,"overrides":overrides}),
    )
}

#[test]
fn a_selection_that_is_nowhere_leaves_no_empty_card() {
    let part = node(
        "part",
        Some("chip"),
        "rectangle",
        json!({"width":10,"height":10}),
    );
    let with = |parts| with_component(json!([use_of(json!({}))]), parts);
    let mut tab = fixture::tab(with(json!([part])));
    fixture::load(&mut tab);
    tab.select(Some("use/part".into()));
    let mut window = Window::around(tab);
    assert!(window.shows("Rectangle"));
    // An agent deletes the part; the tab may still have it selected.
    fixture::receive(&mut window.tab, 2, with(json!([])));
    fixture::load(&mut window.tab);
    window.tab.select(Some("use/part".into()));
    window.pass(0.1, Vec::new());
    assert!(window.shows("Nothing selected"), "{:?}", window.texts);
}

/// A project with a token "Ink" that is light under the theme `dark`.
fn themed(nodes: serde_json::Value) -> Tab {
    let json = fixture::snapshot("p", "P", 1, nodes);
    let mut json: serde_json::Value = serde_json::from_str(&json).unwrap();
    json["tokens"] = json!([{"id":"ink","name":"Ink","type":"color",
        "value":{"default":"#111111","themes":{"dark":"#eeeeee"}}}]);
    let mut tab = Tab::new("p".into(), "P".into());
    tab.receive(Arc::new(Document::parse(&json.to_string()).unwrap()));
    fixture::load(&mut tab);
    tab
}

#[test]
fn a_frame_without_a_picture_has_its_own_theme() {
    let ink = json!({"tokenId":"ink"});
    let frame = json!({"width":300,"height":200,"theme":"dark","fill":ink});
    let broken = json!({"text":"a","fontId":"gone","fontSize":10,"lineHeight":12,"fill":ink});
    let mut tab = themed(json!([
        node("home", None, "page", json!({})),
        node("f", Some("home"), "frame", frame),
        node("t", Some("f"), "text", broken),
    ]));
    assert!(tab.frame_error("f").is_some() && tab.model.frame("f").is_none());
    for id in ["f", "t"] {
        tab.select(Some(id.into()));
        let mut window = Window::around(tab);
        assert_eq!(window.click("Copy Fill"), "#EEEEEE", "{id}");
        tab = window.tab;
    }
}

#[test]
fn what_an_instance_changes_has_the_theme_of_the_place_it_changes() {
    let mut tab = themed(with_component(
        json!([use_of(json!({
            "deep":{"fill":{"tokenId":"ink"}},
            "flat":{"stroke":{"color":{"tokenId":"ink"}}},
        }))]),
        json!([
            node(
                "night",
                Some("chip"),
                "frame",
                json!({"theme":"dark","width":9,"height":9})
            ),
            node(
                "deep",
                Some("night"),
                "rectangle",
                json!({"width":9,"height":9})
            ),
            node(
                "flat",
                Some("chip"),
                "rectangle",
                json!({"width":9,"height":9})
            ),
        ]),
    ));
    assert_eq!(tab.frame_error("screen"), None);
    tab.select(Some("use".into()));
    let mut window = Window::around(tab);
    assert_eq!(window.click("Copy Fill"), "#EEEEEE");
    assert_eq!(window.click("Copy Stroke"), "#111111");
}

impl Window {
    /// The texts painted on the row of this control, from left to right.
    fn on_the_row_of(&self, name: &str) -> Vec<(&str, Rect)> {
        let row = self.named.iter().find(|(label, _)| label.starts_with(name));
        let row = row.unwrap_or_else(|| panic!("no {name:?}")).1;
        let on = |rect: &Rect| row.y_range().contains(rect.center().y);
        let mut texts: Vec<_> = self.texts.iter().filter(|(_, at)| on(at)).collect();
        texts.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
        texts
            .iter()
            .map(|(text, at)| (text.as_str(), *at))
            .collect()
    }
}

#[test]
fn an_animation_whose_last_value_is_too_long_shows_its_start() {
    let window = Window::open("card");
    let row = window.on_the_row_of("Copy Fill: #FFFFFF00");
    let [(name, left), (value, right)] = row[..] else {
        panic!("{row:?}")
    };
    assert_eq!(name, "Fill");
    assert!(
        value.starts_with("Surface/raised") && value.ends_with('…'),
        "{value}"
    );
    let others = window.on_the_row_of("Copy Opacity: 0% to 100%");
    let end = others.last().unwrap().1.right();
    assert!(right.left() > left.right() && right.right() <= end + 1.0);
}

#[test]
fn a_long_name_leaves_a_changed_text_its_room() {
    let name = "Primary call to action button label of the first card";
    let text = |id: &str, name: &str| node(id, Some("chip"), "text", json!({"name":name}));
    let mut tab = fixture::tab(with_component(
        json!([use_of(json!({
            "a":{"text":"Pay"}, "b":{"text":"A text of twenty-four c"}, "c":{"text":"Pay"},
        }))]),
        json!([text("a", name), text("b", name), text("c", "Label")]),
    ));
    fixture::load(&mut tab);
    tab.select(Some("use".into()));
    let window = Window::around(tab);
    let row = window.on_the_row_of(&format!("Copy {name}: Pay"));
    assert_eq!(row.last().unwrap().0, "Pay");
    assert!(row[0].0.ends_with('…') && row[0].1.right() < row[1].1.left());
    // Both are long: the name keeps half of the row at least.
    let row = window.on_the_row_of(&format!("Copy {name}: A text"));
    assert!(
        row[0].1.width() > 100.0 && row[1].1.width() > 100.0,
        "{row:?}"
    );
    let row = window.on_the_row_of("Copy Label: Pay");
    assert_eq!((row[0].0, row[1].0), ("Label", "Pay"));
}

#[test]
fn rows_out_of_view_are_not_painted_and_still_there_for_the_keyboard() {
    let mut overrides = serde_json::Map::new();
    let parts = (0..200).map(|number| {
        let id = format!("part-{number:03}");
        overrides.insert(id.clone(), json!({"fill":"#123456","opacity":0.5}));
        node(
            &id,
            Some("chip"),
            "rectangle",
            json!({"width":10,"height":10}),
        )
    });
    let parts: Vec<_> = parts.collect();
    let inside = json!([use_of(json!(overrides))]);
    let mut tab = fixture::tab(with_component(inside, json!(parts)));
    fixture::load(&mut tab);
    tab.select(Some("use".into()));
    let mut window = Window::around(tab);
    assert!(window.texts.len() < 150, "{} texts", window.texts.len());
    let rows = window
        .named
        .iter()
        .filter(|(name, _)| name.starts_with("Copy Opacity"));
    assert_eq!(rows.count(), 200, "a screen reader has all of them");

    window.press(Key::Tab, Modifiers::NONE);
    while !window.focused().starts_with("Copy Width") {
        window.press(Key::Tab, Modifiers::NONE);
    }
    for _ in 0..80 {
        window.press(Key::ArrowDown, Modifiers::NONE);
    }
    for _ in 0..60 {
        window.pass(0.05, Vec::new());
    }
    let id = window.context.memory(|memory| memory.focused());
    let row = window.context.read_response(id.unwrap()).unwrap().rect;
    let mut texts = window.texts.iter();
    assert!(
        row.bottom() < window.height && texts.any(|(_, at)| row.contains_rect(*at)),
        "the row that has the focus came into view"
    );
}
