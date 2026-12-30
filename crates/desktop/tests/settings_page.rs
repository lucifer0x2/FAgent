//! The settings page as a user drives it, by the names a screen reader hears, over the real
//! state and backend and without a window.
#[allow(dead_code)]
mod support;

use egui::{accesskit::Role, pos2, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect};
use fagent_desktop::{
    agents::{Agents, Limits, Machine},
    backend::{Backend, Message, Notify},
    core::Core,
    lod::Preset,
    login::{Login, State, System},
    secrets::MemorySecrets,
    settings::{Mode, Settings},
    ui::{self, Action, Pick, Section},
};
use std::{
    path::Path,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};
use support::{fake_agents, free_port, service, started, Mcp};

struct App {
    core: Core,
    messages: mpsc::Receiver<Message>,
    context: egui::Context,
    /// egui's clock, in seconds; it runs only with the passes.
    time: f64,
    size: egui::Vec2,
    /// Paths the page asked for.
    picks: Vec<Pick>,
    /// The name of what the keyboard is on.
    focused: Option<String>,
}

impl App {
    fn launch(config: &Path, root: &Path) -> Self {
        let (sender, messages) = mpsc::channel();
        let sender = Mutex::new(sender);
        let notify: Notify = Arc::new(move |message| {
            let _ = sender.lock().unwrap().send(message);
        });
        let secrets = Arc::new(MemorySecrets::default());
        let backend = Backend::spawn(service(), secrets, config.into(), notify).unwrap();
        let settings = Settings {
            data_root: Some(root.into()),
            ..Settings::default()
        };
        let context = egui::Context::default();
        ui::install(&context);
        context.enable_accesskit();
        let core = Core::new(backend, config.into(), settings).with_login(login(config));
        let mut app = Self {
            core,
            messages,
            context,
            time: 0.0,
            // High enough for every card.
            size: egui::vec2(1440.0, 1200.0),
            picks: Vec::new(),
            focused: None,
        };
        app.until("the database is open", Core::is_local);
        app
    }

    fn until(&mut self, what: &str, done: impl Fn(&Core) -> bool) {
        let started = Instant::now();
        while !done(&self.core) {
            assert!(started.elapsed() < Duration::from_secs(20), "{what}");
            if let Ok(message) = self.messages.recv_timeout(Duration::from_millis(20)) {
                self.core.receive(message, None);
            }
        }
    }

    /// One pass; returns every control and text: role, name and center.
    fn pass(&mut self, events: Vec<Event>) -> Vec<(Role, String, Pos2)> {
        self.time += 0.05;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let mut output = self.context.run_ui(input, |ui| {
            self.core.build(ui, &mut actions);
        });
        // Nothing is painted here.
        output.textures_delta.clear();
        for action in actions {
            match action {
                Action::Pick(pick) => self.picks.push(pick),
                action => self.core.act(action, None),
            }
        }
        let tree = output.platform_output.accesskit_update.unwrap();
        let focused = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
        self.focused = focused.and_then(|(_, node)| Some(node.label()?.to_owned()));
        let named = tree.nodes.iter().filter_map(|(_, node)| {
            let bounds = node.bounds()?;
            let center = pos2(
                ((bounds.x0 + bounds.x1) / 2.0) as f32,
                ((bounds.y0 + bounds.y1) / 2.0) as f32,
            );
            let name = node.label().or(node.value())?;
            Some((node.role(), name.to_owned(), center))
        });
        named.collect()
    }

    fn shows(&mut self, name: &str) -> bool {
        self.pass(Vec::new());
        self.pass(Vec::new()).iter().any(|(_, n, _)| n == name)
    }

    fn place(&mut self, name: &str) -> Pos2 {
        let nodes = self.pass(Vec::new());
        let is_control = |(role, n, _): &&(Role, String, Pos2)| n == name && *role != Role::Label;
        let found = nodes.iter().find(is_control);
        found
            .unwrap_or_else(|| panic!("no {name:?} in {nodes:?}"))
            .2
    }

    fn click(&mut self, name: &str) {
        self.pass(Vec::new());
        let mut at = self.place(name);
        // The page may still be scrolling to a section.
        loop {
            let next = self.place(name);
            if next == at {
                break;
            }
            at = next;
        }
        self.pass(vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            self.pass(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        // Two clicks of a test are never a double click.
        self.pass(vec![Event::PointerGone]);
        self.time += 0.5;
    }

    fn key(&mut self, key: Key) {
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

    /// Replaces the text of a field.
    fn enter(&mut self, name: &str, text: &str) {
        self.click(name);
        self.pass(vec![Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }]);
        self.pass(vec![Event::Text(text.into())]);
    }

    fn page_is_open(&self) -> bool {
        self.core.ui.settings.is_some()
    }
}

fn login(config: &Path) -> Login {
    let program = Path::new("/opt/fagent-desktop");
    Login::new(System::MacOs, &config.join("agents"), program)
}

#[test]
fn the_trays_mcp_switch_leaves_an_open_page_as_it_is() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = App::launch(config.path(), root.path());
    app.core.settings.mcp.port = free_port();
    app.core.show_settings(Section::Connection);
    let typed = root.path().join("typed");
    app.enter("Data folder", typed.to_str().unwrap());
    app.core.toggle_mcp();
    app.until("MCP is on", |core| core.status.listener.is_some());
    assert!(app.page_is_open());
    app.click("Apply changes");
    app.until("the settings are saved", |core| core.ui.settings.is_none());
    assert_eq!(app.core.settings.data_root, Some(typed));
    assert!(app.core.settings.mcp.enabled, "the page knew of the switch");
}

#[test]
fn launch_at_login_and_the_folder_change_on_apply_and_not_before() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = App::launch(config.path(), root.path());
    app.core.show_settings(Section::Connection);
    app.click("Launch FAgent at login");
    app.click("Browse…");
    assert_eq!(app.picks, [Pick::DataFolder(root.path().into())]);
    let chosen = root.path().join("chosen");
    let pick = app.picks.remove(0);
    app.core.picked(pick.clone(), None);
    app.core.picked(pick, Some(chosen.clone()));
    assert_eq!(login(config.path()).state(), State::Off);
    assert!(!chosen.exists());

    app.click("Apply changes");
    app.until("the settings are saved", |core| core.ui.settings.is_none());
    assert_eq!(login(config.path()).state(), State::On);
    assert_eq!(app.core.settings.data_root, Some(chosen.clone()));
    assert!(chosen.exists());

    // The page shows the real state, and Cancel changes nothing.
    app.core.show_settings(Section::Connection);
    app.click("Launch FAgent at login");
    app.click("Cancel");
    assert!(!app.page_is_open());
    assert_eq!(login(config.path()).state(), State::On);
    app.core.show_settings(Section::Connection);
    app.click("Launch FAgent at login");
    app.click("Apply changes");
    app.until("the settings are saved", |core| core.ui.settings.is_none());
    assert_eq!(login(config.path()).state(), State::Off);
    app.core.quit();
}

#[test]
fn a_login_item_that_cannot_be_written_keeps_the_page_open_with_the_rest_saved() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = App::launch(config.path(), root.path());
    app.core.show_settings(Section::Connection);
    app.click("Launch FAgent at login");
    app.click("Restore open tabs and views on launch");
    std::fs::write(config.path().join("agents"), "in the way").unwrap();
    app.click("Apply changes");
    app.until("the failure is shown", |core| {
        let form = core.ui.settings.as_ref();
        form.is_some_and(|form| !form.is_applying()) && !core.settings.restore_session
    });
    let nodes = app.pass(Vec::new());
    let told = |(_, name, _): &(Role, String, Pos2)| {
        name.starts_with("Launch at login could not be changed")
    };
    assert!(nodes.iter().any(told), "{nodes:?}");
    app.core.quit();
}

#[test]
fn escape_tabs_and_the_gear_leave_the_page() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = App::launch(config.path(), root.path());
    app.core.show_settings(Section::Connection);
    app.enter("Port", "4000");
    // Also from inside a field.
    app.key(Key::Escape);
    assert!(!app.page_is_open());
    app.core.act(Action::Settings(Section::Connection), None);
    assert!(app.page_is_open());
    app.core.act(Action::Settings(Section::Database), None);
    assert!(app.page_is_open(), "the status bar only moves on the page");
    app.core.act(Action::Settings(Section::Connection), None);
    assert!(app.page_is_open(), "so does its first item");
    app.click("Settings");
    assert!(!app.page_is_open(), "the gear closes what it opened");
    app.core.show_settings(Section::Connection);
    app.core.act(Action::Select(None), None);
    assert!(!app.page_is_open());
    assert_eq!(app.core.settings.mcp.port, 3847, "nothing was applied");

    // While Apply runs, Escape waits for its answer.
    app.core.show_settings(Section::Connection);
    app.click("Restore open tabs and views on launch");
    app.click("Apply changes");
    app.key(Key::Escape);
    assert!(app.page_is_open());
    app.until("the answer closes it", |core| core.ui.settings.is_none());
    app.core.quit();
}

#[test]
fn the_keyboard_reaches_every_control_in_the_smallest_window() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = App::launch(config.path(), root.path());
    app.size = egui::vec2(980.0, 600.0);
    let home = config.path().join("home");
    let shell = fake_agents::home(&home, &["claude", "codex"]);
    let machine = Machine::new(home, shell, Vec::new(), Limits::default());
    app.core = app.core.with_agents(Agents::new(machine));
    app.core.show_settings(Section::Connection);
    app.until("the agents are found", |core| {
        core.agents().seen().is_some()
    });
    let page = Rect::from_min_max(pos2(0.0, 58.0), pos2(980.0, 564.0));
    let mut stops: Vec<String> = Vec::new();
    // Once around: each of the window's stops, those outside the page as well.
    for _ in 0..60 {
        app.key(Key::Tab);
        // The page scrolls to it.
        for _ in 0..10 {
            app.pass(Vec::new());
        }
        let focused = app.context.memory(|memory| memory.focused());
        let response = focused.and_then(|id| app.context.read_response(id));
        if let Some(rect) = response.map(|response| response.rect) {
            let outside_the_page = rect.bottom() <= page.top() || rect.top() >= page.bottom();
            assert!(outside_the_page || page.contains_rect(rect), "{rect:?}");
        }
        match app.focused.clone() {
            Some(name) if stops.first() == Some(&name) => break,
            Some(name) => stops.push(name),
            None => {}
        }
    }
    let first = stops.iter().position(|name| name == "Local");
    assert_eq!(
        stops[first.expect("the page's first control")..],
        [
            "Local",
            "External server",
            "MCP server",
            "Port",
            "Test port",
            "Check the agents again",
            "Choose another config folder for Claude Code…",
            "Turn on MCP and install: Claude Code",
            "Choose another config folder for Codex…",
            "Turn on MCP and install: Codex",
            "SQLite",
            "PostgreSQL",
            "Data folder",
            "Browse…",
            "Test connection",
            "Launch FAgent at login",
            "Restore open tabs and views on launch",
            "Check a project when it opens",
            "Cancel",
            "Apply changes",
        ]
    );
    app.core.quit();
}

#[test]
fn the_level_of_detail_changed_during_an_apply_is_kept() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = App::launch(config.path(), root.path());
    app.core.show_settings(Section::Connection);
    app.click("Restore open tabs and views on launch");
    app.click("Apply changes");
    let before = app.core.settings.detail;
    let other = Preset::ALL.into_iter().find(|preset| *preset != before);
    app.core.act(Action::Select(None), None);
    app.core.act(Action::Detail(other.unwrap()), None);
    app.until("the settings are saved", |core| {
        !core.settings.restore_session
    });
    assert_eq!(app.core.settings.detail, other.unwrap());
    let saved = Settings::load(config.path()).unwrap();
    assert_eq!(saved, app.core.settings);
    app.core.quit();
}

#[test]
fn connecting_to_the_server_on_the_port_asks_before_it_closes_a_tab() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let other = tempfile::tempdir().unwrap();
    let agent = tokio::runtime::Runtime::new().unwrap();
    let port = free_port();
    let owner = agent.block_on(started(other.path(), Some(port)));
    agent.block_on(async { Mcp::connect(&owner).await.project("theirs").await });
    let store = fagent_storage::Store::open(root.path()).unwrap();
    store.create_project("mine", "Mine").unwrap();
    drop(store);

    let mut app = App::launch(config.path(), root.path());
    app.until(
        "the project is listed",
        |core| matches!(core.projects(), Some(Ok(projects)) if projects.len() == 1),
    );
    let project = app.core.projects().unwrap().as_ref().unwrap()[0].clone();
    app.core.act(Action::Open(project), None);
    app.core.show_settings(Section::Mcp);
    app.enter("Port", &port.to_string());
    app.click("Test port");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !app.shows("Connect to it") {
        assert!(Instant::now() < deadline, "the port is tested");
        if let Ok(message) = app.messages.recv_timeout(Duration::from_millis(20)) {
            app.core.receive(message, None);
        }
    }
    app.click("Connect to it");
    assert!(app.shows("Switching servers will close 1 project tab."));
    assert_eq!(app.core.tabs.len(), 1);
    app.click("Keep tabs");
    assert!(app.page_is_open() && app.core.settings.mode == Mode::Local);
    app.click("Apply changes");
    app.click("Close tabs and apply");
    app.until("the app reads the other server", |core| {
        core.ui.settings.is_none() && !core.is_local()
    });
    assert_eq!(app.core.settings.mode, Mode::External);
    assert!(app.core.tabs.is_empty());
    app.core.quit();
}
