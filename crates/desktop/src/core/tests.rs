//! What the core tells its backend about the projects in memory, and what it does with an answer.
//! No backend runs: its commands are only written down.
use super::*;
use crate::{
    settings::Settings,
    tab::fixture::{self, node},
    ui::Section,
};
use fagent_server::embed::{ResidentMemory, ResidentProject};
use serde_json::json;
use tokio::sync::mpsc::UnboundedReceiver;

pub(super) struct App {
    pub core: Core,
    pub commands: UnboundedReceiver<Command>,
    context: egui::Context,
    pub dir: tempfile::TempDir,
}

fn listed(id: &str) -> ProjectRef {
    ProjectRef {
        project_id: id.into(),
        slug: id.into(),
        name: id.to_uppercase(),
        revision: 1,
    }
}

fn usage(projects: &[&str]) -> Usage {
    let projects = projects.iter().map(|project| ResidentProject {
        project_id: (*project).to_owned(),
        bytes: 9 << 20,
    });
    Usage::new(ResidentMemory {
        projects: projects.collect(),
        ..ResidentMemory::default()
    })
}

impl App {
    /// With tabs for `open` and all projects in memory.
    pub fn new(open: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (backend, commands) = Backend::recording();
        let mut core = Core::new(backend, dir.path().into(), Settings::default());
        core.running = true;
        core.receive(
            Message::Projects(Ok(["a", "b", "c"].map(listed).into())),
            None,
        );
        core.receive(Message::Memory(usage(&["a", "b", "c"])), None);
        for id in open {
            let page = node("page", None, "page", json!({}));
            core.tabs.push(fixture::named(id, id, json!([page])));
        }
        let context = egui::Context::default();
        ui::install(&context);
        let mut app = Self {
            core,
            commands,
            context,
            dir,
        };
        app.told();
        app
    }

    pub fn frame(&mut self) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440.0, 900.0),
            )),
            ..egui::RawInput::default()
        };
        let mut actions = Vec::new();
        let output = self.context.run_ui(input, |ui| {
            self.core.build(ui, &mut actions);
        });
        output.drop_without_applying_deltas();
        assert!(actions.is_empty());
    }

    /// The commands since the last time.
    pub fn told(&mut self) -> Vec<String> {
        let mut told = Vec::new();
        while let Ok(command) = self.commands.try_recv() {
            told.push(match command {
                Command::Start(_) => "start".into(),
                Command::Apply(_) => "apply".into(),
                Command::Open(project) => format!("open {project}"),
                Command::Close(project) => format!("close {project}"),
                Command::Unload(project) => format!("unload {project}"),
                Command::Watch(watched) => format!("watch {watched:?}"),
                Command::Cover(request) => {
                    let how = if request.kept_only { "kept " } else { "" };
                    format!("{how}cover {}", request.project)
                }
                Command::StopCover => "stop the cover".into(),
                Command::List => "list".into(),
                _ => "another".into(),
            });
        }
        told
    }

    fn unload(&mut self, project: &str) {
        self.core.act(Action::Unload(project.into()), None);
    }

    pub fn open(&self) -> Vec<&str> {
        self.core
            .tabs
            .iter()
            .map(|tab| tab.project.as_str())
            .collect()
    }
}

/// "Show node" of a message, for a tab behind the front that nobody has looked at yet.
#[test]
fn a_node_is_shown_in_a_tab_that_was_never_in_front() {
    let mut app = App::new(&["a"]);
    let frame = json!({"width":10,"height":10});
    let page = |id: &str| node(id, None, "page", json!({}));
    let nodes = json!([
        page("home"),
        node("first", Some("home"), "frame", frame.clone()),
        page("other"),
        node("bad", Some("other"), "frame", frame),
    ]);
    app.core.tabs.push(fixture::named("b", "B", nodes));
    app.core.active = Some(0);
    let show = Action::Show {
        project: "b".into(),
        node: "bad".into(),
    };
    app.core.act(show, None);
    while app.core.load() {}
    let tab = &app.core.tabs[1];
    assert_eq!(app.core.active, Some(1));
    assert_eq!(tab.page().map(|page| page.id.as_str()), Some("other"));
    assert_eq!((tab.selection(), tab.focused()), (Some("bad"), Some("bad")));
}

#[test]
fn an_unload_closes_the_tabs_of_the_project_first() {
    let mut app = App::new(&["a", "b"]);
    app.unload("a");
    assert_eq!(app.told(), ["close a", "unload a"]);
    assert_eq!(app.open(), ["b"]);
    app.unload("c");
    assert_eq!(app.told(), ["unload c"], "without a tab");
}

/// One project has one tab today, and will have several.
#[test]
fn it_closes_every_tab_of_the_project_and_the_front_moves_as_if_by_hand() {
    let order = ["a", "b", "a", "c", "a"];
    for front in 0..order.len() {
        let mut app = App::new(&order);
        app.core.active = Some(front);
        app.unload("a");
        assert_eq!(app.told(), ["close a", "close a", "close a", "unload a"]);
        assert_eq!(app.open(), ["b", "c"]);
        // Where one keeps closing the tab in front, or closes those behind it.
        let expected = match front {
            0 | 1 => 0,
            _ => 1,
        };
        assert_eq!(app.core.active, Some(expected), "{front}");
    }
    let mut app = App::new(&["a", "a"]);
    app.core.active = Some(1);
    app.unload("a");
    assert_eq!(app.core.active, None, "the library");
}

#[test]
fn the_library_that_comes_to_the_front_does_not_have_the_cover_drawn() {
    let mut app = App::new(&["a"]);
    app.core.active = Some(0);
    app.frame();
    app.told();
    app.unload("a");
    app.frame();
    let mut told = Vec::new();
    for _ in 0..3 {
        told.extend(app.told());
        let running = told.last().unwrap().rsplit(' ').next().unwrap().to_owned();
        app.core.receive(
            Message::Cover {
                project: running,
                cover: None,
                last: true,
            },
            None,
        );
        app.frame();
    }
    assert_eq!(told[..2], ["close a", "unload a"]);
    let covers: Vec<_> = told.iter().filter(|told| told.contains("cover")).collect();
    assert_eq!(covers, ["kept cover a", "cover b", "cover c"]);
}

#[test]
fn a_cover_on_its_way_is_stopped_before_its_project_is_unloaded() {
    let mut app = App::new(&[]);
    app.frame();
    assert!(app.told().contains(&"cover a".to_owned()));
    app.unload("b");
    assert_eq!(app.told(), ["unload b"], "another one's goes on");
    app.unload("a");
    assert_eq!(app.told(), ["stop the cover", "unload a"]);
    app.frame();
    assert_eq!(app.told(), ["kept cover a"]);
    // Once it is opened, its cover may be drawn again.
    app.core.act(Action::Open(listed("a")), None);
    app.frame();
    app.core.act(Action::Select(None), None);
    app.told();
    app.frame();
    assert_eq!(
        app.told(),
        ["cover a", "list"]
            .map(str::to_owned)
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
    );
}

#[test]
fn the_backend_hears_once_what_is_on_screen() {
    let mut app = App::new(&["a"]);
    app.core.active = Some(0);
    app.frame();
    assert_eq!(app.told(), ["watch Total"]);
    app.frame();
    assert!(app.told().is_empty());
    app.core.hidden();
    app.core.hidden();
    assert_eq!(app.told(), ["watch Nothing"]);
    // What arrives meanwhile is kept, and nothing is asked for.
    app.core.receive(Message::Memory(usage(&["a"])), None);
    assert!(app.told().is_empty());
    app.frame();
    assert_eq!(app.told(), ["watch Total"]);
}

#[test]
fn another_connection_has_nothing_in_memory_until_it_says_so() {
    let mut app = App::new(&["a"]);
    let applied = |result| Message::Applied {
        result,
        status: Status {
            mode: "Local".into(),
            ..Status::default()
        },
        saved: None,
    };
    app.core.receive(applied(Ok(Applied::Restarted)), None);
    assert!(app.core.memory().is_some(), "the storage is the same");
    app.core.receive(applied(Ok(Applied::Switched)), None);
    assert_eq!(app.core.memory(), None);
}

#[test]
fn a_question_keeps_cmd_w_from_the_tabs_and_ends_with_the_window() {
    let mut app = App::new(&["a"]);
    app.core.active = Some(0);
    app.core.ui.memory.ask("a");
    assert!(app.core.close_front(None), "the window stays, too");
    assert_eq!(app.open(), ["a"]);
    app.core.hidden();
    assert!(!app.core.ui.memory.is_asking());
    // The tray's "Settings".
    app.core.ui.memory.ask("a");
    app.core.show_settings(Section::Connection);
    assert!(!app.core.ui.memory.is_asking());
    assert!(app.core.close_front(None) && app.core.close_front(None));
    assert!(app.open().is_empty());
}
