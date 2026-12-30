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
