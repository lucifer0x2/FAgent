//! The page as a user drives it, in the whole shell and without a backend.
use super::super::{build, UiState};
use super::*;
use crate::{
    agents::Agents,
    login,
    service::Status,
    settings::{Engine, Mode, Settings},
    tab::{
        fixture::{self, node},
        Tab,
    },
};
use egui::{
    accesskit, text_edit::TextEditState, Event, Id, Key, Modifiers, PointerButton, Pos2, RawInput,
    Vec2,
};
use serde_json::json;
use std::time::Duration;

const URL: &str = "postgresql://design:hunter2@db/fagent";

/// The shell with one open project and the settings page in front.
pub(super) struct Window {
    pub size: Vec2,
    context: egui::Context,
    tabs: Vec<Tab>,
    pub settings: Settings,
    pub status: Status,
    pub agents: Agents,
    state: UiState,
    pub actions: Vec<Action>,
    pub named: Vec<(accesskit::Role, String, Rect)>,
    /// The name of what has the focus.
    pub focus: Option<String>,
    time: f64,
}

impl Window {
    pub fn open(settings: Settings) -> Self {
        let context = egui::Context::default();
        crate::ui::install(&context);
        context.enable_accesskit();
        let frame = json!({"width":400,"height":300});
        let mut tab = fixture::tab(json!([
            node("home", None, "page", json!({})),
            node("frame", Some("home"), "frame", frame),
        ]));
        fixture::load(&mut tab);
        let mut window = Self {
            size: vec2(1440.0, 900.0),
            context,
            tabs: vec![tab],
            settings,
            status: Status::default(),
            agents: Agents::unavailable("Not in this test"),
            state: UiState::default(),
            actions: Vec::new(),
            named: Vec::new(),
            focus: None,
            time: 0.0,
        };
        window.open_page();
        window
    }

    /// Where Apply would close the tab: the data folder is another one.
    fn with_another_folder() -> Self {
        let mut window = Self::open(Settings {
            data_root: Some("/srv/designs".into()),
            ..Settings::default()
        });
        window.form().data_root = "/srv/other".into();
        window.settle();
        window
    }

    /// A page of its own, as the gear opens it.
    fn open_page(&mut self) {
        let off = login::State::Off;
        let form = SettingsForm::new(&self.settings, off, Section::Connection);
        self.state.settings = Some(form);
        self.settle();
    }

    pub fn form(&mut self) -> &mut SettingsForm {
        self.state.settings.as_mut().expect("the page is open")
    }

    /// One pass; returns when egui wants the next one.
    pub fn pass(&mut self, events: Vec<Event>) -> Duration {
        self.time += 1.0 / 60.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..RawInput::default()
        };
        let mut output = self.context.run_ui(input, |ui| {
            let shell = Shell {
                tabs: &mut self.tabs,
                active: Some(0),
                projects: None,
                opened: &Default::default(),
                status: &self.status,
                running: true,
                problem: None,
                settings: &self.settings,
                agents: &self.agents,
                memory: None,
                state: &mut self.state,
            };
            build(ui, shell, &mut self.actions);
        });
        // Nothing is painted here.
        output.textures_delta.clear();
        let tree = output.platform_output.accesskit_update.unwrap();
        let focus = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
        self.focus = focus.and_then(|(_, node)| node.label().map(str::to_owned));
        let named = tree.nodes.iter().filter_map(|(_, node)| {
            let at = node.bounds()?;
            let [x0, y0, x1, y1] = [at.x0, at.y0, at.x1, at.y1].map(|side| side as f32);
            let rect = Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
            let name = node.label().or(node.value())?;
            Some((node.role(), name.to_owned(), rect))
        });
        self.named = named.collect();
        output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    pub fn settle(&mut self) {
        for _ in 0..300 {
            if self.pass(Vec::new()) > Duration::from_millis(100) {
                return;
            }
        }
        panic!("the window never rests");
    }

    pub fn at(&self, name: &str) -> Pos2 {
        let is_control = |role| role != accesskit::Role::Label;
        let mut named = self.named.iter();
        let found = named.find(|(role, label, _)| is_control(*role) && label == name);
        let found = found.unwrap_or_else(|| panic!("nothing named {name:?} in {:?}", self.named));
        found.2.center()
    }

    /// So many clicks, as fast as those of a double click: a few frames apart.
    pub fn clicks(&mut self, name: &str, count: usize) {
        // Not a double click with the one before.
        self.time += 1.0;
        let pos = self.at(name);
        self.pass(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false].repeat(count) {
            self.pass(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
            for _ in 0..3 {
                self.pass(Vec::new());
            }
        }
    }

    pub fn click(&mut self, name: &str) {
        self.clicks(name, 1);
    }

    /// A click that can be the second one of a double click.
    pub fn click_soon(&mut self, name: &str) {
        self.time -= 1.0;
        self.click(name);
    }

    /// So many passes, for a page with something that turns.
    pub fn settle_for(&mut self, passes: usize) {
        for _ in 0..passes {
            self.pass(Vec::new());
        }
    }

    pub fn press_quickly(&mut self, key: Key) {
        for pressed in [true, false] {
            self.pass(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    /// A key that goes down so many times before it comes up: more than once while it is held.
    pub fn press(&mut self, key: Key, modifiers: Modifiers, times: usize) {
        for step in 0..=times {
            self.pass(vec![Event::Key {
                key,
                physical_key: None,
                pressed: step < times,
                repeat: false,
                modifiers,
            }]);
            self.settle();
        }
    }

    pub fn tab_to(&mut self, name: &str) {
        for _ in 0..100 {
            if self.focus.as_deref() == Some(name) {
                return;
            }
            self.press(Key::Tab, Modifiers::NONE, 1);
        }
        panic!("the Tab key never gets to {name:?}: {:?}", self.focus);
    }

    /// Types into a field, and waits until egui takes the text for a step to undo.
    fn enter(&mut self, name: &str, text: &str) -> Id {
        self.click(name);
        self.pass(vec![Event::Text(text.into())]);
        self.time += 2.0;
        self.settle();
        let focused = self.context.memory(|memory| memory.focused());
        focused.expect("the field has the focus")
    }

    fn asks(&self) -> bool {
        self.state.settings.as_ref().unwrap().is_confirming()
    }
}

type Text = fn(&SettingsForm) -> &str;
type Way = fn(&mut Window);

/// Both fields a password can stand in: the settings that show each, its name, and its text.
fn secrets() -> [(Settings, &'static str, Text); 2] {
    let settings = Settings::default();
    [
        (
            Settings {
                engine: Engine::Postgresql,
                ..settings.clone()
            },
            "Connection URL",
            |form| &form.postgres_url,
        ),
        (
            Settings {
                mode: Mode::External,
                ..settings
            },
            "Password (optional)",
            |form| &form.viewer_password,
        ),
    ]
}

#[test]
fn a_password_that_was_typed_leaves_with_the_page_in_whatever_way_it_closes() {
    let ways: [(&str, Way); 3] = [
        ("Cancel", |window| window.click("Cancel")),
        ("Escape", |window| {
            window.press(Key::Escape, Modifiers::NONE, 1);
        }),
        // An answer to Apply, a tab, the library: the app closes it, also while nothing is drawn.
        ("the app", |window| window.state.settings = None),
    ];
    for (settings, field, text) in secrets() {
        for (way, close) in ways {
            let mut window = Window::open(settings.clone());
            let id = window.enter(field, URL);
            assert_eq!(text(window.form()), URL);
            assert!(TextEditState::load(&window.context, id).is_some());
            close(&mut window);
            assert!(window.state.settings.is_none(), "{field}: {way}");
            assert!(
                TextEditState::load(&window.context, id).is_none(),
                "{field}: egui still has it after {way}"
            );
            window.open_page();
            window.click(field);
            window.press(Key::Z, Modifiers::COMMAND, 1);
            assert_eq!(text(window.form()), "", "{field}: undone after {way}");
        }
    }
}

#[test]
fn a_typed_password_can_be_undone_while_its_page_is_open() {
    for (settings, field, text) in secrets() {
        let mut window = Window::open(settings);
        window.enter(field, "first");
        window.enter(field, "second");
        window.press(Key::Z, Modifiers::COMMAND, 1);
        assert_eq!(text(window.form()), "first", "{field}");
    }
}

#[test]
fn a_second_press_answers_no_question_that_just_came_or_went() {
    let mut window = Window::with_another_folder();
    window.clicks("Apply changes", 2);
    assert!(window.asks() && window.actions.is_empty());
    window.clicks("Keep tabs", 2);
    assert!(window.state.settings.is_some(), "the page stays open");
    assert!(!window.asks());
    // Two clicks that are none of a double click do what they say.
    window.click("Apply changes");
    window.click("Keep tabs");
    assert!(!window.asks());
    window.click("Cancel");
    assert!(window.state.settings.is_none());

    window.open_page();
    window.form().data_root = "/srv/other".into();
    window.click("Apply changes");
    window.click("Close tabs and apply");
    assert!(matches!(window.actions[..], [Action::Apply { .. }]));
}

#[test]
fn a_held_key_answers_no_question_that_just_came_or_went() {
    let mut window = Window::with_another_folder();
    for key in [Key::Space, Key::Enter] {
        // Escape takes the focus away.
        window.tab_to("Apply changes");
        window.press(key, Modifiers::NONE, 4);
        assert!(window.asks() && window.actions.is_empty(), "{key:?}");
        window.press(Key::Escape, Modifiers::NONE, 4);
        assert!(!window.asks(), "{key:?}");
    }
    window.press(Key::Escape, Modifiers::NONE, 1);
    assert!(window.state.settings.is_none(), "pressed again, it closes");
}

#[test]
fn the_buttons_keep_the_focus_when_their_words_change() {
    let mut window = Window::with_another_folder();
    window.tab_to("Apply changes");
    window.press(Key::Space, Modifiers::NONE, 1);
    assert_eq!(window.focus.as_deref(), Some("Close tabs and apply"));
    window.press(Key::Tab, Modifiers::SHIFT, 1);
    assert_eq!(window.focus.as_deref(), Some("Keep tabs"));
    window.press(Key::Enter, Modifiers::NONE, 1);
    assert_eq!(window.focus.as_deref(), Some("Cancel"));
    assert!(window.state.settings.is_some());
}

#[test]
fn the_tab_key_stops_only_at_what_has_a_name() {
    let mut window = Window::open(Settings::default());
    // The cards do not fit: the buttons stand on a bar.
    window.size = vec2(980.0, 600.0);
    window.settle();
    let mut stops = Vec::new();
    for _ in 0..40 {
        window.press(Key::Tab, Modifiers::NONE, 1);
        if window.context.memory(|memory| memory.focused()).is_some() {
            stops.push(window.focus.clone().unwrap_or_default());
        }
    }
    assert!(stops.contains(&"Apply changes".to_owned()));
    assert!(stops.iter().all(|name| !name.is_empty()), "{stops:?}");
}

#[test]
fn the_check_of_projects_is_a_switch_of_local_mode_that_goes_with_apply() {
    let name = "Check a project when it opens";
    let mut window = Window::open(Settings::default());
    // High enough for the last card.
    window.size.y = 1200.0;
    window.settle();
    window.click(name);
    assert!(window.form().settings.validate_on_load);
    window.click("Apply changes");
    let [Action::Apply { draft, .. }] = &window.actions[..] else {
        panic!("it was not applied");
    };
    assert!(draft.settings.validate_on_load);
    assert!(!draft.switches(&window.settings), "the tabs stay open");

    let mut window = Window::open(Settings {
        mode: Mode::External,
        validate_on_load: true,
        ..Settings::default()
    });
    window.size.y = 1200.0;
    window.settle();
    assert!(!window.named.iter().any(|(_, label, _)| label == name));
    // Local mode has it as it was.
    window.form().settings.mode = Mode::Local;
    window.settle();
    window.click(name);
    assert!(!window.form().settings.validate_on_load);
}
