//! The switch of Dev Mode in the pill under the board, by pointer and by key.
use super::tests::Window;
use crate::{
    session::DevMode,
    ui::{layout, Tool},
};
use egui::{
    accesskit::{Node, NodeId, Role, Toggled},
    pos2, vec2, Event, Key, Modifiers, PointerButton, Rect,
};

const NAME: &str = "Dev Mode";

impl Window {
    /// The shell as a screen reader gets it.
    pub(super) fn read(size: egui::Vec2) -> Self {
        let mut window = Self::open();
        window.size = size;
        window.context().enable_accesskit();
        window.settle();
        window
    }

    fn nodes(&self) -> &[(NodeId, Node)] {
        &self.tree.as_ref().expect("a tree").nodes
    }

    /// A control by its name, and where it is.
    fn control(&self, name: &str) -> (&Node, Rect) {
        let mut nodes = self.nodes().iter().map(|(_, node)| node);
        let node = nodes.find(|node| node.label() == Some(name));
        let node = node.unwrap_or_else(|| panic!("no {name}"));
        let at = node.bounds().unwrap();
        let place = [at.x0, at.y0, at.x1, at.y1].map(|side| side as f32);
        let [left, top, right, bottom] = place;
        (
            node,
            Rect::from_min_max(pos2(left, top), pos2(right, bottom)),
        )
    }

    /// What a screen reader says of the switch; the board does as it says.
    fn is_on(&self) -> bool {
        let (node, _) = self.control(NAME);
        assert_eq!(node.role(), Role::Button);
        let on = node.toggled() == Some(Toggled::True);
        assert!(on || node.toggled() == Some(Toggled::False));
        assert_eq!(self.state.dev_mode, DevMode(on));
        on
    }

    pub(super) fn focused(&self) -> Option<&str> {
        let tree = self.tree.as_ref()?;
        let mut nodes = tree.nodes.iter();
        nodes.find(|(id, _)| *id == tree.focus)?.1.label()
    }

    /// Goes on with the Tab key to a control whose name begins with this.
    pub(super) fn tab_to(&mut self, name: &str) {
        for _ in 0..80 {
            self.key(Key::Tab, Modifiers::NONE);
            self.settle();
            if self
                .focused()
                .is_some_and(|focused| focused.starts_with(name))
            {
                return;
            }
        }
        panic!("the Tab key never comes to {name}");
    }

    /// A key goes down, repeats itself three times and comes up.
    pub(super) fn hold(&mut self, key: Key) {
        for (pressed, repeat) in [
            (true, false),
            (true, true),
            (true, true),
            (true, true),
            (false, false),
        ] {
            self.pass(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.settle();
    }

    fn switch(&mut self) {
        let (_, place) = self.control(NAME);
        self.click(place.center());
        self.settle();
    }
}

#[test]
fn it_is_on_at_first_and_a_click_switches_it_whatever_the_tool() {
    let mut window = Window::read(vec2(1440.0, 900.0));
    assert!(window.is_on());
    window.switch();
    assert!(!window.is_on());
    assert_eq!(window.state.tool, Tool::Select);
    window.key(Key::H, Modifiers::NONE);
    window.settle();
    assert!(!window.is_on());
    window.switch();
    assert!(window.is_on());
    assert_eq!(window.state.tool, Tool::Hand);
}

#[test]
fn shift_d_switches_it_once_for_each_press() {
    let mut window = Window::read(vec2(1440.0, 900.0));
    for on in [false, true] {
        window.key(Key::D, Modifiers::SHIFT);
        window.settle();
        assert_eq!(window.is_on(), on);
    }
    // Held, it repeats itself.
    for repeat in [false, true] {
        window.pass(vec![Event::Key {
            key: Key::D,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: Modifiers::SHIFT,
        }]);
    }
    window.settle();
    assert!(!window.is_on());
    // Other keys, and while a menu or a text field has them.
    let command = Modifiers::COMMAND | Modifiers::SHIFT;
    for modifiers in [Modifiers::NONE, Modifiers::COMMAND, command] {
        window.key(Key::D, modifiers);
    }
    window.click_with(PointerButton::Secondary, window.at(200.0, 300.0));
    window.key(Key::D, Modifiers::SHIFT);
    window.settle();
    assert!(!window.is_on(), "a menu is open");
    window.key(Key::Escape, Modifiers::NONE);
    window.typing = true;
    window.pass(Vec::new());
    window.key(Key::D, Modifiers::SHIFT);
    // It never rests: the caret blinks.
    window.pass(Vec::new());
    assert!(!window.is_on(), "a field has the keyboard");
}

#[test]
fn the_tab_key_finds_it_after_the_hand_and_enter_switches_it() {
    let mut window = Window::read(vec2(1440.0, 900.0));
    let next = |window: &mut Window| {
        window.key(Key::Tab, Modifiers::NONE);
        window.settle();
    };
    window.tab_to("Hand tool");
    next(&mut window);
    assert_eq!(window.focused(), Some(NAME));
    window.key(Key::Enter, Modifiers::NONE);
    window.settle();
    assert!(!window.is_on());
    assert_eq!(window.tab().selection(), None, "it is no step on the board");
    next(&mut window);
    assert_eq!(window.focused(), Some("Zoom out"));
}

#[test]
fn the_menu_and_the_steps_do_not_need_it() {
    let mut window = Window::open();
    window.state.dev_mode = DevMode(false);
    window.click(window.at(50.0, 100.0));
    window.key(Key::Enter, Modifiers::NONE);
    assert_eq!(window.tab().selection(), Some("box"));
    window.key(Key::Enter, Modifiers::SHIFT);
    assert_eq!(window.tab().selection(), Some("left"));
    window.click_with(PointerButton::Secondary, window.at(200.0, 300.0));
    window.settle();
    assert_eq!(window.tab().selection(), Some("box"));
    assert!(egui::Popup::is_any_open(window.context()));
}

#[test]
fn everything_in_the_pill_has_its_place_in_the_smallest_window() {
    let names = [
        "Select tool",
        "Hand tool",
        NAME,
        "Zoom out",
        "Zoom, ",
        "Zoom in",
        "Zoom to fit",
        "Full screen",
    ];
    for width in [980.0, 1000.0, 1440.0] {
        let mut window = Window::read(vec2(width, 600.0));
        let board = Rect::from_min_max(
            pos2(0.0, layout::TOP_BAR),
            pos2(width, 600.0 - layout::STATUS_BAR),
        );
        let cards = layout::cards(board, true);
        let mut left = cards.controls.left();
        for name in names {
            let label = window.nodes().iter().find_map(|(_, node)| {
                let label = node.label()?;
                let is_it = label == name || (name.ends_with(' ') && label.starts_with(name));
                is_it.then(|| label.to_owned())
            });
            let (_, place) = window.control(&label.unwrap());
            assert!(place.left() > left, "{name} at {width}");
            assert!(cards.controls.contains_rect(place), "{name} at {width}");
            left = place.right();
        }
        window.switch();
        assert!(!window.is_on(), "{width}");
    }
}

#[test]
fn a_key_that_is_held_uses_a_button_of_the_pill_once() {
    for key in [Key::Enter, Key::Space] {
        let mut window = Window::read(vec2(1440.0, 900.0));
        window.tab_to(NAME);
        window.hold(key);
        assert!(!window.is_on(), "{key:?}");
        window.tab_to("Full screen");
        window.hold(key);
        assert_eq!(window.actions().len(), 1, "{key:?}");

        // The zoom menu opens and stays; a row closes it, as a click on it does.
        window.tab_to("Zoom, ");
        window.hold(key);
        assert!(egui::Popup::is_any_open(window.context()), "{key:?}");
        window.tab_to("200%");
        window.click(window.at(-20.0, 300.0));
        assert!(!egui::Popup::is_any_open(window.context()));

        let mut window = Window::read(vec2(1440.0, 900.0));
        window.click(window.at(50.0, 100.0));
        window.tab_to("Zoom, ");
        window.hold(key);
        window.tab_to("200%");
        window.hold(key);
        assert!((window.tab().camera.zoom - 2.0).abs() < 1e-9, "{key:?}");
        assert!(!egui::Popup::is_any_open(window.context()), "{key:?}");
        assert_eq!(window.tab().selection(), Some("left"), "{key:?}");
    }
}
