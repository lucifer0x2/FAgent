//! Which of the commands on their way an answer is for, and what a failure leaves. No backend
//! runs: the tests answer in its place, in the order it does.
use super::{tests::App, *};
use crate::{
    lod::Preset,
    login::{State, System},
    settings::Draft,
    source::ExportFormat,
    tab::fixture::{self, node},
    ui::Section,
};
use serde_json::json;
use std::path::Path;

fn on(root: &str) -> Settings {
    Settings {
        data_root: Some(root.into()),
        ..Settings::default()
    }
}

fn at(url: &str) -> Settings {
    Settings {
        mode: Mode::External,
        external_url: url.into(),
        ..Settings::default()
    }
}

/// The settings page's Apply.
fn apply(settings: Settings, login: Option<bool>) -> Action {
    Action::Apply {
        draft: Box::new(Draft::new(settings)),
        login,
    }
}

fn locked() -> ApplyError {
    ApplyError::Locked {
        root: "/srv/designs".into(),
        servers: Vec::new(),
    }
}

fn silent() -> ApplyError {
    let message = "The server did not answer in time";
    ApplyError::External(SourceError::new("SERVER_UNREACHABLE", message))
}

fn local() -> Status {
    Status {
        mode: "Local".into(),
        ..Status::default()
    }
}

fn switch(dir: &Path) -> Login {
    Login::new(System::Xdg, &dir.join("agents"), Path::new("/opt/fagent"))
}

impl App {
    /// As at launch: the saved settings are on their way.
    fn launched(settings: Settings) -> Self {
        let mut app = Self::new(&[]);
        let dir = app.dir.path().to_path_buf();
        settings.save(&dir).unwrap();
        let (backend, commands) = Backend::recording();
        app.core = Core::new(backend, dir.clone(), settings).with_login(switch(&dir));
        app.commands = commands;
        assert_eq!(app.told(), ["start"]);
        app
    }

    fn failed(&mut self, error: ApplyError) {
        let message = Message::Applied {
            result: Err(error),
            status: self.core.status.clone(),
            saved: None,
        };
        self.core.receive(message, None);
    }

    /// The backend runs `saved`, after it has written them to the file.
    fn runs(&mut self, saved: Settings) {
        saved.save(self.dir.path()).unwrap();
        self.core.receive(
            Message::Applied {
                result: Ok(Applied::Switched),
                status: local(),
                saved: Some(Box::new(saved)),
            },
            None,
        );
    }

    /// The answer to the launch and to "Try again", which save nothing.
    fn started(&mut self) {
        self.core.receive(
            Message::Applied {
                result: Ok(Applied::Switched),
                status: local(),
                saved: None,
            },
            None,
        );
    }

    fn page_is_applying(&self) -> bool {
        self.core
            .ui
            .settings
            .as_ref()
            .is_some_and(|form| form.is_applying())
    }

    fn file(&self) -> Settings {
        Settings::load(self.dir.path()).unwrap()
    }
}

#[test]
fn the_failure_of_the_launch_is_no_answer_to_the_apply_behind_it() {
    let mut app = App::launched(at("http://127.0.0.1:4000"));
    app.core.act(apply(on("/srv/designs"), Some(true)), None);
    app.core.show_settings(Section::Connection);
    app.failed(silent());
    assert!(app.page_is_applying(), "its own answer is still to come");
    app.runs(on("/srv/designs"));
    assert!(app.core.ui.settings.is_none());
    assert_eq!(switch(app.dir.path()).state(), State::On);
    assert!(app.core.ui.notices.is_empty());
}

#[test]
fn the_trays_switch_is_no_answer_to_the_page_applied_behind_it() {
    let mut app = App::launched(on("/srv/designs"));
    app.started();
    app.core.toggle_mcp();
    app.core.act(apply(on("/srv/other"), Some(true)), None);
    app.core.show_settings(Section::Connection);
    assert_eq!(app.told().len(), 2);
    let mut switched = on("/srv/designs");
    switched.mcp.enabled = true;
    app.runs(switched);
    assert!(app.page_is_applying());
    assert_eq!(switch(app.dir.path()).state(), State::Off);
    app.runs(on("/srv/other"));
    assert!(app.core.ui.settings.is_none());
    assert_eq!(switch(app.dir.path()).state(), State::On);
}

#[test]
fn try_again_waits_for_what_was_asked_before() {
    let mut app = App::launched(on("/srv/designs"));
    app.core.act(Action::Retry, None);
    assert!(app.told().is_empty(), "the launch goes on");
    app.failed(locked());
    app.core.act(Action::ConnectTo(4000), None);
    app.core.act(Action::Retry, None);
    assert_eq!(app.told(), ["apply"], "it would undo it");
    assert!(app.core.is_blocked(), "the reason stays readable");
    app.runs(at("http://127.0.0.1:4000"));
    app.told();
    app.core.act(Action::Retry, None);
    assert_eq!(app.told(), ["start"]);
}

#[test]
fn a_page_opened_while_another_ones_apply_runs_waits_with_it() {
    for works in [true, false] {
        let mut app = App::launched(on("/srv/designs"));
        app.started();
        app.core.show_settings(Section::Connection);
        app.core.act(apply(on("/srv/other"), None), None);
        assert!(app.core.close_front(None));
        app.core.show_settings(Section::Connection);
        assert!(app.page_is_applying(), "nothing is typed for nothing");
        if works {
            app.runs(on("/srv/other"));
            assert!(app.core.ui.settings.is_none());
        } else {
            app.failed(locked());
            assert!(app.core.ui.settings.is_some() && !app.page_is_applying());
            assert!(app.core.ui.notices.is_empty(), "the page says it");
        }
    }
    // The tray's switch leaves a page alone.
    let mut app = App::launched(on("/srv/designs"));
    app.started();
    app.core.toggle_mcp();
    app.core.show_settings(Section::Connection);
    assert!(!app.page_is_applying());
}

#[test]
fn a_failed_apply_does_not_hide_why_nothing_runs() {
    let mut app = App::launched(on("/srv/designs"));
    app.failed(locked());
    let blocked = Problem::Apply(locked());
    assert_eq!(app.core.problem(), Some(&blocked));
    app.core.act(apply(at("http://127.0.0.1:4000"), None), None);
    app.core.show_settings(Section::Connection);
    app.failed(silent());
    assert!(!app.page_is_applying());
    assert!(app.core.close_front(None));
    assert_eq!(app.core.problem(), Some(&blocked));
    assert!(app.core.ui.notices.is_empty(), "the page said it");

    // Without a page there is no other place for it.
    app.core.act(Action::ConnectTo(4000), None);
    app.failed(silent());
    assert_eq!(app.core.problem(), Some(&blocked));
    assert_eq!(app.core.ui.notices, ["The server did not answer in time"]);
    // The saved settings have a reason of their own.
    app.told();
    app.core.act(Action::Retry, None);
    app.failed(ApplyError::Database("Gone".into()));
    let gone = Problem::Apply(ApplyError::Database("Gone".into()));
    assert_eq!(app.core.problem(), Some(&gone));
}

#[test]
fn a_launch_that_ended_for_an_apply_begins_again_when_that_fails() {
    let mut app = App::launched(at("http://127.0.0.1:4000"));
    app.core.act(Action::ConnectTo(5000), None);
    app.core.act(apply(on("/srv/other"), None), None);
    assert_eq!(app.told(), ["apply", "apply"]);
    app.core.receive(Message::GivenUp, None);
    app.failed(silent());
    assert!(app.told().is_empty(), "it would undo the second one");
    app.failed(locked());
    assert_eq!(app.told(), ["start"]);
    assert!(
        !app.core.is_blocked(),
        "nothing says yet that it cannot run"
    );
    app.failed(silent());
    assert_eq!(app.core.problem(), Some(&Problem::Apply(silent())));
    assert!(app.told().is_empty());
}

#[test]
fn the_level_of_detail_never_brings_the_old_connection_back() {
    let other = |settings: Settings, detail| Settings { detail, ..settings };
    let mut app = App::launched(on("/srv/designs"));
    app.started();
    let first = app.core.settings.detail;
    assert_ne!(first, Preset::Fast);
    app.core.act(Action::Detail(Preset::Fast), None);
    assert_eq!(app.file(), other(on("/srv/designs"), Preset::Fast));
    app.core.act(Action::Detail(first), None);
    assert!(app.told().is_empty(), "nothing that runs changes for it");
    app.core.act(apply(on("/srv/other"), None), None);
    // The backend has saved, and still closes what ran before.
    on("/srv/other").save(app.dir.path()).unwrap();
    app.core.act(Action::Detail(Preset::Fast), None);
    assert_eq!(app.file(), on("/srv/other"));
    app.core.act(Action::Detail(first), None);
    app.runs(on("/srv/other"));
    assert_eq!(app.file(), on("/srv/other"), "there and back");

    // The answer has the level from before.
    app.core.act(apply(on("/srv/third"), None), None);
    app.core.act(Action::Detail(Preset::Fast), None);
    app.runs(on("/srv/third"));
    assert_eq!(app.core.settings, other(on("/srv/third"), Preset::Fast));
    assert_eq!(app.file(), app.core.settings);

    // What failed leaves the file from before it.
    app.core.act(apply(on("/srv/fourth"), None), None);
    app.core.act(Action::Detail(first), None);
    app.failed(locked());
    assert_eq!(app.file(), on("/srv/third"));

    // Nobody receives the answer to an Apply that ends with the app.
    app.core.act(apply(on("/srv/last"), None), None);
    app.core.act(Action::Detail(Preset::Fast), None);
    on("/srv/last").save(app.dir.path()).unwrap();
    app.core.quit();
    assert_eq!(app.file(), other(on("/srv/last"), Preset::Fast));
}

/// A project that was opened while the switch was on its way is followed on the new connection,
/// whose tab is gone.
#[test]
fn another_connection_ends_what_follows_the_tabs() {
    let mut app = App::new(&["a", "b"]);
    app.runs(Settings::default());
    assert!(app.open().is_empty());
    assert_eq!(app.told(), ["close a", "close b"]);
}

#[test]
fn an_export_is_of_the_newest_revision_the_tab_has() {
    let mut app = App::new(&["a"]);
    let page = node("page", None, "page", json!({}));
    fixture::load(&mut app.core.tabs[0]);
    fixture::receive(&mut app.core.tabs[0], 7, json!([page]));
    // The library is in front, so the board has not taken it yet.
    assert_eq!(app.core.tabs[0].document().unwrap().revision, 1);
    let export = Export {
        project: "a".into(),
        node: "page".into(),
        revision: 1,
        format: ExportFormat::Png,
        file_name: "Card.png".into(),
    };
    app.core
        .picked(Pick::Export(export), Some("/srv/Card.png".into()));
    assert_eq!(app.core.ui.exporting.as_ref().unwrap().revision, 7);
}
