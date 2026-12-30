use super::super::{build, Action, Shell, Tool, UiState};
use super::*;
use crate::{
    memory::Usage,
    service::Status,
    settings::Settings,
    source::SourceError,
    tab::fixture::{self, node},
};
use egui::{accesskit, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Vec2};
use fagent_server::embed::{ResidentMemory, ResidentProject};
use serde_json::json;
use std::time::Duration;

const SIZE: Vec2 = vec2(1440.0, 900.0);
/// On the frame of the board.
const BOARD: Pos2 = pos2(700.0, 450.0);
const QUESTION: &str = "Unload Atlas from memory?";

/// The shell with "Atlas" and "Harbor" in memory, of which Atlas is open.
struct Window {
    size: Vec2,
    context: egui::Context,
    tabs: Vec<Tab>,
    active: Option<usize>,
    projects: Result<Vec<ProjectRef>, SourceError>,
    usage: Option<Usage>,
    state: UiState,
    settings: Settings,
    actions: Vec<Action>,
    named: Vec<(accesskit::Role, String, Rect)>,
    /// The popover and the dialog on screen.
    areas: Vec<String>,
    focus: Option<String>,
    time: f64,
}

fn usage(megabytes: &[(&str, u64)]) -> Usage {
    let projects = megabytes
        .iter()
        .map(|(project, megabytes)| ResidentProject {
            project_id: (*project).to_owned(),
            bytes: megabytes * 1024 * 1024,
        });
    Usage::new(ResidentMemory {
        projects: projects.collect(),
        ..ResidentMemory::default()
    })
}

fn listed(project: &str, name: &str) -> ProjectRef {
    ProjectRef {
        project_id: project.into(),
        slug: project.into(),
        name: name.into(),
        revision: 1,
    }
}

/// Of project "atlas", showing one of its two pages.
fn atlas(page: &str) -> Tab {
    let frame = json!({"name":"Card","width":400,"height":300,"fill":"#ffffff"});
    let mut tab = fixture::named(
        "atlas",
        "Atlas",
        json!([
            node("cover", None, "page", json!({"name":"Cover"})),
            node("frame", Some("cover"), "frame", frame),
            node("guides", None, "page", json!({"name":"City guides"})),
        ]),
    );
    fixture::load(&mut tab);
    tab.show_page(page);
    tab
}

impl Window {
    fn new() -> Self {
        let context = egui::Context::default();
        crate::ui::install(&context);
        context.enable_accesskit();
        let mut window = Self {
            size: SIZE,
            context,
            tabs: vec![atlas("cover")],
            active: Some(0),
            projects: Ok(vec![listed("atlas", "Atlas"), listed("harbor", "Harbor")]),
            usage: Some(usage(&[("atlas", 148), ("harbor", 38)])),
            state: UiState::default(),
            settings: Settings::default(),
            actions: Vec::new(),
            named: Vec::new(),
            areas: Vec::new(),
            focus: None,
            time: 0.0,
        };
        window.settle();
        window
    }

    /// With the list open.
    fn open() -> Self {
        let mut window = Self::new();
        window.click("Memory in use: 186 MB");
        assert!(window.state.memory.is_open());
        window
    }

    /// With the question about Atlas, asked with the pointer.
    fn asking() -> Self {
        let mut window = Self::open();
        window.click("Unload Atlas from memory");
        assert!(
            window.state.memory.is_asking() && window.areas.iter().any(|name| name == QUESTION)
        );
        window
    }

    /// One pass; returns when egui wants the next one.
    fn pass(&mut self, events: Vec<Event>) -> Duration {
        self.time += 1.0 / 60.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..RawInput::default()
        };
        let status = Status {
            mode: "Local".into(),
            database: Some("SQLite".into()),
            ..Status::default()
        };
        let mut output = self.context.run_ui(input, |ui| {
            let shell = Shell {
                tabs: &mut self.tabs,
                active: self.active,
                projects: Some(&self.projects),
                opened: &Default::default(),
                status: &status,
                running: true,
                problem: None,
                settings: &self.settings,
                agents: &crate::agents::Agents::unavailable(""),
                memory: self.usage.as_ref(),
                state: &mut self.state,
            };
            build(ui, shell, &mut self.actions);
        });
        // Nothing is painted here.
        output.textures_delta.clear();
        let tree = output.platform_output.accesskit_update.unwrap();
        let focus = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
        self.focus = focus.and_then(|(_, node)| node.label().map(str::to_owned));
        let areas = tree
            .nodes
            .iter()
            .filter(|(_, node)| node.bounds().is_none());
        let areas = areas.filter_map(|(_, node)| node.label().map(str::to_owned));
        self.areas = areas.collect();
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

    /// Brings the settings page to the front.
    fn show_settings(&mut self) {
        let login = crate::login::State::Off;
        let section = crate::ui::Section::Connection;
        let form = crate::ui::SettingsForm::new(&self.settings, login, section);
        self.state.settings = Some(form);
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..300 {
            if self.pass(Vec::new()) > Duration::from_secs(1) {
                return;
            }
        }
        panic!("the window never rests");
    }

    fn find(&self, name: &str) -> Option<Rect> {
        let found = self.named.iter().find(|(_, label, _)| label == name);
        found.map(|(_, _, rect)| *rect)
    }

    fn at(&self, name: &str) -> Rect {
        let found = self.find(name);
        found.unwrap_or_else(|| panic!("nothing named {name:?} in {:?}", self.named))
    }

    fn shows(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    /// The names that tell of a row, in their order on screen.
    fn rows(&self) -> Vec<&str> {
        let pages = ["Cover", "City guides"];
        let is_row = |role, name: &str| role == accesskit::Role::ListItem && !pages.contains(&name);
        let rows = self.named.iter();
        let mut rows: Vec<_> = rows
            .filter(|(role, name, _)| is_row(*role, name))
            .map(|(_, name, rect)| (rect.top(), name.as_str()))
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, name)| name).collect()
    }

    /// So many clicks, as fast as those of a double click: a few frames apart.
    fn clicks_at(&mut self, at: Pos2, count: usize) {
        self.pass(vec![Event::PointerMoved(at)]);
        for pressed in [true, false].repeat(count) {
            self.pass(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
            for _ in 0..3 {
                self.pass(Vec::new());
            }
        }
        self.settle();
    }

    fn click_at(&mut self, at: Pos2) {
        self.clicks_at(at, 1);
    }

    fn click(&mut self, name: &str) {
        // Not a double click with the one before.
        self.time += 1.0;
        self.click_at(self.at(name).center());
    }

    fn press_with(&mut self, modifiers: Modifiers, key: Key) {
        for pressed in [true, false] {
            self.pass(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
        self.settle();
    }

    fn press(&mut self, key: Key) {
        self.press_with(Modifiers::NONE, key);
    }

    /// Keeps a key down until it has repeated itself a few times.
    fn hold(&mut self, key: Key) {
        for pressed in [true, true, true, true, false] {
            self.pass(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
            self.settle();
        }
    }

    /// Presses Tab until this control has the focus.
    fn tab_to(&mut self, name: &str) {
        for _ in 0..100 {
            if self.focus.as_deref() == Some(name) {
                return;
            }
            self.press(Key::Tab);
        }
        panic!(
            "the Tab key never gets to {name:?}, now at {:?}",
            self.focus
        );
    }

    /// The projects to unload that were asked for since the last time; nothing else was.
    fn unloaded(&mut self) -> Vec<String> {
        let actions = std::mem::take(&mut self.actions).into_iter();
        let unloads = actions.map(|action| match action {
            Action::Unload(project) => project,
            _ => panic!("another action"),
        });
        unloads.collect()
    }
}

mod list;
mod question;
