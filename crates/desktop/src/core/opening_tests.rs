//! A project that ended the last run is not opened by itself. No backend runs: the tests answer
//! in its place.
use super::{tests::App, *};
use crate::{
    backend::Live,
    opening::{self, Project},
    session::SavedTab,
    tab::fixture::{self, node},
    ui::Offer,
};
use serde_json::json;
use std::{path::Path, sync::Arc};

fn settings() -> Settings {
    Settings {
        data_root: Some("/srv/designs".into()),
        ..Settings::default()
    }
}

fn saved(project: &str) -> SavedTab {
    SavedTab {
        project: project.into(),
        name: project.to_uppercase(),
        page: "second".into(),
        camera: None,
        selection: None,
    }
}

/// An app that has its database, after a run whose session had `tabs`.
fn launch(dir: &Path, tabs: &[&str]) -> App {
    let session = Session {
        connection: Session::connection(&settings()),
        tabs: tabs.iter().map(|project| saved(project)).collect(),
        active: tabs.first().map(|project| (*project).to_owned()),
        window: None,
    };
    session.save(dir).unwrap();
    let mut app = App::new(&[]);
    let (backend, commands) = Backend::recording();
    app.core = Core::new(backend, dir.into(), settings());
    app.commands = commands;
    app.told();
    app
}

fn connected(mut app: App) -> App {
    let applied = Message::Applied {
        result: Ok(Applied::Switched),
        status: Status::default(),
        saved: None,
    };
    app.core.receive(applied, None);
    app
}

/// The projects in the file.
fn written(dir: &Path) -> Vec<String> {
    let (_, now) = opening::Opening::load(dir);
    let id = |project: Project| project.project;
    now.projects.into_iter().map(id).collect()
}

fn answer(app: &mut App, project: &str) {
    let nodes = json!([
        node("page", None, "page", json!({})),
        node(
            "frame",
            Some("page"),
            "frame",
            json!({"width":10,"height":10})
        ),
    ]);
    let snapshot = fixture::snapshot(project, project, 1, nodes);
    let document = Arc::new(crate::board::Document::parse(&snapshot).unwrap());
    let project = project.into();
    app.core
        .receive(Message::Snapshot { project, document }, None);
}

#[test]
fn a_project_is_written_down_until_it_is_on_screen() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(launch(dir.path(), &["a", "b"]));
    assert_eq!(app.told(), ["open a", "open b"]);
    assert_eq!(written(dir.path()), ["a", "b"]);
    // Nobody works on it behind the front once it is read.
    answer(&mut app, "b");
    assert_eq!(written(dir.path()), ["a"]);
    answer(&mut app, "a");
    assert!(written(dir.path()).is_empty());
    // Its page is made for the first time.
    app.core.active = Some(0);
    app.core.load();
    assert_eq!(written(dir.path()), ["a"]);
    while app.core.load() {}
    assert_eq!(written(dir.path()), ["a"], "not on screen yet");
    app.core.shown();
    assert!(written(dir.path()).is_empty());
    app.core.load();
    assert!(written(dir.path()).is_empty(), "only the first time counts");

    // The other one, when it comes to the front; hidden before it was seen, it is left alone.
    app.core.act(Action::Select(Some(1)), None);
    app.core.load();
    assert_eq!(written(dir.path()), ["b"]);
    app.core.hidden();
    assert!(written(dir.path()).is_empty());
    app.core.load();
    app.core.close(1, None);
    assert!(written(dir.path()).is_empty());
}

#[test]
fn an_error_on_screen_is_an_end_too() {
    let dir = tempfile::tempdir().unwrap();
    let ends: [fn(&mut Core); 3] = [
        |core| {
            let live = Live::Lost(SourceError::new("INVALID_RESPONSE", "No"));
            let project = "a".into();
            core.receive(Message::Live { project, live }, None);
        },
        |core| {
            let (project, error) = ("a".into(), "Newer".into());
            core.receive(Message::Unreadable { project, error }, None);
        },
        |core| core.tabs[0].fail(),
    ];
    for end in ends {
        let mut app = connected(launch(dir.path(), &["a"]));
        app.core.load();
        assert_eq!(written(dir.path()), ["a"]);
        end(&mut app.core);
        app.core.load();
        app.core.shown();
        assert!(written(dir.path()).is_empty());
    }
}

#[test]
fn what_ended_the_last_run_is_offered_and_not_opened() {
    let dir = tempfile::tempdir().unwrap();
    // Killed while it opens two of its three tabs.
    let mut app = connected(launch(dir.path(), &["a", "b", "c"]));
    answer(&mut app, "c");
    assert_eq!(written(dir.path()), ["a", "b"]);
    drop(app);

    let mut app = connected(launch(dir.path(), &["a", "b", "c"]));
    assert_eq!(app.told(), ["open c"]);
    assert_eq!(app.open(), ["c"]);
    assert_eq!(app.core.active, None, "the front one is not there");
    let said = "“A” was not opened again: FAgent ended last time before it was on screen.";
    assert_eq!(app.core.ui.notices[0], said);
    assert_eq!(app.core.ui.notices.len(), 2);

    // Opened from the message, it is where it was; from the library, the message goes as well.
    let Some(Offer::Open { tab }) = app.core.ui.notices[0].offer.clone() else {
        panic!("nothing is offered");
    };
    assert_eq!(tab, saved("a"));
    app.core.act(Action::Reopen(tab), None);
    assert_eq!(app.told(), ["open a"]);
    assert_eq!(app.core.active, Some(1));
    assert_eq!(app.core.tabs[1].saved(), saved("a"));
    app.core.open(ProjectRef {
        project_id: "b".into(),
        slug: "b".into(),
        name: "B".into(),
        revision: 1,
    });
    assert!(app.core.ui.notices.is_empty());
    app.core.quit();
    assert!(!dir.path().join(opening::FILE).exists(), "a normal end");
}

#[test]
fn an_app_that_could_not_go_on_tells_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(launch(dir.path(), &["a"]));
    app.core.quit_after_failure();
    assert_eq!(written(dir.path()), ["a"]);
}

#[test]
fn a_launch_that_connects_to_nothing_tells_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    drop(connected(launch(dir.path(), &["a"])));
    // Its database is locked, for example.
    launch(dir.path(), &["a"]).core.quit();
    assert_eq!(written(dir.path()), ["a"]);
    let app = connected(launch(dir.path(), &["a"]));
    assert!(app.open().is_empty());
    assert_eq!(app.core.ui.notices.len(), 1);
}

#[test]
fn projects_of_another_connection_are_not_offered() {
    let dir = tempfile::tempdir().unwrap();
    let other = opening::Projects {
        connection: "another".into(),
        projects: vec![Project {
            project: "a".into(),
            name: "A".into(),
        }],
    };
    crate::files::write(&dir.path().join(opening::FILE), &other).unwrap();
    let app = connected(launch(dir.path(), &["a"]));
    assert_eq!(app.open(), ["a"]);
    assert!(app.core.ui.notices.is_empty());
}
