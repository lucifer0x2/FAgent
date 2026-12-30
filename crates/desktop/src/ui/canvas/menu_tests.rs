use super::{
    super::tests::{Asked, Window},
    *,
};
use crate::ui::{Export, Tool};
use egui::{Key, Modifiers, PointerButton, Pos2};

const RIGHT: PointerButton = PointerButton::Secondary;

impl Window {
    /// The middle of the row `index` of an open menu that was asked for at `at`, with `layers`
    /// layers in it. There is room for it right and below.
    fn row(&self, at: Pos2, layers: usize, index: usize) -> Pos2 {
        let line = if index < layers { 0.0 } else { DIVIDER };
        at + vec2(WIDTH / 2.0, PADDING + ROW * (index as f32 + 0.5) + line)
    }

    fn is_open(&self) -> bool {
        Popup::is_any_open(self.context())
    }

    /// Asks for the menu at a point of the frame `left`, whose middle has `box` in it.
    fn ask(&mut self, x: f64, y: f64) -> Pos2 {
        let at = self.at(x, y);
        self.click_with(RIGHT, at);
        self.settle();
        at
    }
}

#[test]
fn a_right_click_selects_and_lists_the_layers_under_the_pointer() {
    let mut window = Window::open();
    let at = window.ask(200.0, 300.0);
    assert_eq!(window.tab().selection(), Some("box"));
    assert!(window.is_open());
    // The second one is the frame around it.
    window.click(window.row(at, 2, 1));
    assert_eq!(window.tab().selection(), Some("left"));
    assert!(!window.is_open() && window.actions().is_empty());
    // On the frame beside that node it is the only one.
    let at = window.ask(50.0, 100.0);
    assert_eq!(window.tab().selection(), Some("left"));
    window.click(window.row(at, 1, 1));
    assert_eq!(window.asked(), [Asked::Copied("node=left".into())]);
}

#[test]
fn its_actions_are_those_of_the_inspector() {
    for (index, expected) in [
        Asked::Copied("node=box".into()),
        Asked::Copied("box".into()),
        Asked::Export("box.png".into()),
        Asked::Export("box.svg".into()),
    ]
    .into_iter()
    .enumerate()
    {
        let mut window = Window::open();
        let at = window.ask(200.0, 300.0);
        window.click(window.row(at, 2, 2 + index));
        assert_eq!(window.asked(), [expected]);
        assert!(!window.is_open());
        assert_eq!(window.tab().selection(), Some("box"));
    }
}

#[test]
fn nothing_else_is_exported_while_an_export_runs() {
    let mut window = Window::open();
    window.state.exporting = Some(Export {
        project: "p".into(),
        node: "left".into(),
        revision: 1,
        format: ExportFormat::Png,
        file_name: "left.png".into(),
    });
    let at = window.at(200.0, 300.0);
    // Not until it rests: a spinner turns in the inspector.
    window.click_with(RIGHT, at);
    window.pass(Vec::new());
    window.click(window.row(at, 2, 4));
    assert!(window.actions().is_empty());
}

#[test]
fn a_click_beside_the_menu_only_closes_it() {
    for button in [PointerButton::Primary, RIGHT] {
        let mut window = Window::open();
        window.ask(200.0, 300.0);
        window.click_with(button, window.at(50.0, 100.0));
        window.settle();
        assert!(!window.is_open(), "{button:?}");
        assert_eq!(window.tab().selection(), Some("box"), "{button:?}");
        // The next one counts again.
        window.click_with(button, window.at(50.0, 100.0));
        assert_eq!(window.tab().selection(), Some("left"), "{button:?}");
    }
    // Escape closes it as well, and clears the selection only after that.
    let mut window = Window::open();
    window.ask(200.0, 300.0);
    window.key(Key::Escape, Modifiers::NONE);
    window.settle();
    assert!(!window.is_open());
    assert_eq!(window.tab().selection(), Some("box"));
    window.key(Key::Escape, Modifiers::NONE);
    assert_eq!(window.tab().selection(), None);
}

#[test]
fn there_is_no_menu_without_a_node_or_with_the_hand_tool() {
    let mut window = Window::open();
    window.ask(200.0, 300.0);
    window.key(Key::Escape, Modifiers::NONE);
    window.settle();
    // Between the frames it is a click on nothing.
    window.ask(-20.0, 300.0);
    assert!(!window.is_open());
    assert_eq!(window.tab().selection(), None);
    window.state.tool = Tool::Hand;
    window.ask(200.0, 300.0);
    assert!(!window.is_open());
    assert_eq!(window.tab().selection(), None);
}

#[test]
fn a_menu_goes_with_the_node_it_is_about() {
    use crate::tab::fixture::{self, node};
    use serde_json::json;
    let mut window = Window::open();
    window.ask(200.0, 300.0);
    let frame = json!({"width":400,"height":600,"fill":"#ffffff"});
    let nodes = json!([
        node("home", None, "page", json!({})),
        node("left", Some("home"), "frame", frame),
    ]);
    fixture::receive(window.tab_mut(), 2, nodes);
    fixture::load(window.tab_mut());
    window.settle();
    assert_eq!(window.tab().selection(), None);
    assert!(!window.is_open());
}

const CTRL: Modifiers = Modifiers::CTRL;
const NONE: Modifiers = Modifiers::NONE;

impl Window {
    /// The shell on a system of this kind.
    fn on(system: OperatingSystem) -> Self {
        let window = Self::open();
        window.context().set_os(system);
        window
    }

    /// A click of the primary button with these keys held as it goes down and as it comes up.
    fn click_holding(&mut self, at: Pos2, down: Modifiers, up: Modifiers) {
        self.pass(vec![Event::PointerMoved(at)]);
        self.button_with(PointerButton::Primary, at, true, down);
        self.button_with(PointerButton::Primary, at, false, up);
    }
}

#[test]
fn a_click_with_ctrl_is_a_right_click_on_macos_only() {
    // Ctrl counts when the button goes down, and may be let go before it comes up.
    for up in [CTRL, NONE] {
        let mut window = Window::on(OperatingSystem::Mac);
        let (camera, at) = (window.tab().camera, window.at(200.0, 300.0));
        window.click_holding(at, CTRL, up);
        window.settle();
        assert!(window.is_open());
        assert_eq!(window.tab().selection(), Some("box"));
        assert_eq!(window.tab().camera, camera);
        window.click(window.row(at, 2, 1));
        assert_eq!(window.tab().selection(), Some("left"));
        assert!(!window.is_open());
    }
    let mut window = Window::on(OperatingSystem::Mac);
    window.click_holding(window.at(200.0, 300.0), NONE, CTRL);
    assert_eq!(window.tab().selection(), Some("box"));
    assert!(!window.is_open(), "it began as a plain click");

    let mut window = Window::on(OperatingSystem::Nix);
    window.click_holding(window.at(200.0, 300.0), CTRL, CTRL);
    assert_eq!(window.tab().selection(), Some("box"));
    assert!(!window.is_open(), "elsewhere it is a click");
}

#[test]
fn a_click_that_asks_for_the_menu_is_no_second_one_of_a_double_click() {
    for on_name in [false, true] {
        let place = |window: &Window| match on_name {
            true => window.name(),
            false => window.at(200.0, 300.0),
        };
        let mut window = Window::on(OperatingSystem::Mac);
        let (camera, at) = (window.tab().camera, place(&window));
        window.click(at);
        window.click_holding(at, CTRL, CTRL);
        window.settle();
        assert!(window.is_open(), "{on_name}");
        assert_eq!(window.tab().camera, camera, "{on_name}");
        // Two plain ones still fit the frame.
        let mut window = Window::on(OperatingSystem::Mac);
        window.click(at);
        window.click(at);
        window.settle();
        assert_ne!(window.tab().camera, camera, "{on_name}");
    }
}

#[test]
fn a_drag_with_ctrl_pans_as_any_other() {
    let mut window = Window::on(OperatingSystem::Mac);
    let (camera, from) = (window.tab().camera, window.at(200.0, 300.0));
    window.pass(vec![Event::PointerMoved(from)]);
    window.button_with(PointerButton::Primary, from, true, CTRL);
    for step in 1..=4 {
        window.pass(vec![Event::PointerMoved(
            from + vec2(15.0 * step as f32, 0.0),
        )]);
    }
    let to = from + vec2(60.0, 0.0);
    window.button_with(PointerButton::Primary, to, false, CTRL);
    window.settle();
    assert!((window.tab().camera.x - camera.x - 60.0).abs() < 0.01);
    assert!(!window.is_open());
    assert_eq!(window.tab().selection(), None);
}

#[test]
fn the_name_of_a_frame_has_the_menu_of_the_frame_alone() {
    let by_button = |window: &mut Window, at: Pos2| window.click_with(RIGHT, at);
    let by_ctrl = |window: &mut Window, at: Pos2| window.click_holding(at, CTRL, CTRL);
    for ask in [by_button as fn(&mut Window, Pos2), by_ctrl] {
        let mut window = Window::on(OperatingSystem::Mac);
        let (camera, at) = (window.tab().camera, window.name());
        ask(&mut window, at);
        window.settle();
        assert!(window.is_open());
        assert_eq!(window.tab().selection(), Some("left"));
        assert_eq!(window.tab().camera, camera);
        // The frame, and right after it the first action, at the pointer.
        window.click(window.row(at, 1, 1));
        assert_eq!(window.asked(), [Asked::Copied("node=left".into())]);

        // Beside an open menu it only closes that.
        let mut window = Window::on(OperatingSystem::Mac);
        window.ask(200.0, 300.0);
        ask(&mut window, at);
        window.settle();
        assert!(!window.is_open());
        assert_eq!(window.tab().selection(), Some("box"));

        // For the hand tool the name is part of the board.
        let mut window = Window::on(OperatingSystem::Mac);
        window.state.tool = Tool::Hand;
        ask(&mut window, at);
        window.settle();
        assert!(!window.is_open());
        assert_eq!(window.tab().selection(), None);
    }
}

#[test]
fn the_menu_is_there_when_the_pointer_leaves_the_window_with_the_click() {
    for (button, keys) in [(RIGHT, NONE), (PointerButton::Primary, CTRL)] {
        let mut window = Window::on(OperatingSystem::Mac);
        let at = window.at(200.0, 300.0);
        window.pass(vec![Event::PointerMoved(at)]);
        window.button_with(button, at, true, keys);
        let up = Event::PointerButton {
            pos: at,
            button,
            pressed: false,
            modifiers: keys,
        };
        // One pass has both.
        window.pass(vec![up, Event::PointerGone]);
        window.settle();
        assert!(window.is_open(), "{button:?}");
        // It is where the click was, and it is drawn: its rows can be chosen.
        window.click(window.row(at, 2, 1));
        assert_eq!(window.tab().selection(), Some("left"), "{button:?}");
        assert!(!window.is_open(), "{button:?}");
    }
}

/// What egui keeps open without a menu on the screen would take every click and key of the board.
#[test]
fn a_menu_does_not_outlast_the_board_it_is_on() {
    use crate::tab::fixture::{self, node};
    use serde_json::json;
    let other = || {
        let mut tab = fixture::named(
            "other",
            "Other",
            json!([
                node("home", None, "page", json!({})),
                node(
                    "alone",
                    Some("home"),
                    "frame",
                    json!({"width":400,"height":600})
                ),
                node("next", None, "page", json!({})),
            ]),
        );
        fixture::load(&mut tab);
        tab.select(Some("alone".into()));
        tab
    };
    // Another tab comes to the front, with a selection of its own, then the first one again.
    let mut window = Window::open();
    window.tabs.push(other());
    window.ask(200.0, 300.0);
    assert!(window.is_open());
    window.front = 1;
    window.settle();
    assert!(!window.is_open());
    window.key(Key::Escape, NONE);
    assert_eq!(window.tabs[1].selection(), None, "the keys are the board's");
    window.front = 0;
    window.settle();
    assert!(!window.is_open());
    window.click(window.at(50.0, 100.0));
    assert_eq!(window.tab().selection(), Some("left"));

    // Another page, and a project that is let go of.
    for change in [
        (|tab: &mut Tab| tab.show_page("next")) as fn(&mut Tab),
        Tab::fail,
    ] {
        let mut window = Window::open();
        window.tabs = vec![other()];
        window.settle();
        let place = window.at(200.0, 300.0);
        window.click_with(RIGHT, place);
        window.settle();
        assert!(window.is_open());
        change(window.tab_mut());
        window.settle();
        assert!(!window.is_open());
    }
}

#[test]
fn a_row_chosen_by_a_key_closes_the_menu_and_is_chosen_once() {
    for key in [Key::Enter, Key::Space] {
        let mut window = Window::read(vec2(1440.0, 900.0));
        window.ask(50.0, 100.0);
        let press = |pressed: bool, repeat: bool| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat,
            modifiers: NONE,
        };
        // One that was down before the row had the focus is not meant for it.
        window.pass(vec![press(true, false)]);
        window.tab_to("Export PNG");
        window.pass(vec![press(true, true)]);
        assert!(window.actions().is_empty() && window.is_open(), "{key:?}");
        window.pass(vec![press(false, false)]);
        window.hold(key);
        assert_eq!(
            window.asked(),
            [Asked::Export("left.png".into())],
            "{key:?}"
        );
        assert!(!window.is_open(), "{key:?}");
        // Held Enter does not go on to the first child.
        assert_eq!(window.tab().selection(), Some("left"), "{key:?}");
    }
}
