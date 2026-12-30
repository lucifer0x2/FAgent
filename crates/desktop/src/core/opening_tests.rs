//! A project that ended the last run is not opened by itself. No backend runs: the tests answer
//! in its place.
use super::{tests::App, *};
use crate::{
    backend::Live,
    board::Camera,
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
        ..Session::default()
    };
    session.save(dir).unwrap();
    again(dir)
}

/// The next launch, with the files as the run before left them.
fn again(dir: &Path) -> App {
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
    app.core.shown(false);
    assert_eq!(written(dir.path()), ["a"], "the settings page is in front");
    app.core.shown(true);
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
        app.core.shown(true);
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
    let said = "“A” was not opened again: the last time, FAgent ended before it was on screen.";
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
        held: Vec::new(),
    };
    crate::files::write(&dir.path().join(opening::FILE), &other).unwrap();
    let app = connected(launch(dir.path(), &["a"]));
    assert_eq!(app.open(), ["a"]);
    assert!(app.core.ui.notices.is_empty());
}

#[test]
fn a_server_that_was_away_first_is_not_the_end_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(launch(dir.path(), &["a"]));
    let live = Live::Failed(SourceError::new("SERVER_UNREACHABLE", "No"));
    let project = "a".into();
    app.core.receive(Message::Live { project, live }, None);
    app.core.load();
    app.core.shown(true);
    assert!(written(dir.path()).is_empty(), "nothing is made meanwhile");
    // The next try gets an answer.
    answer(&mut app, "a");
    app.core.load();
    assert_eq!(written(dir.path()), ["a"]);
    while app.core.load() {}
    app.core.shown(true);
    assert!(written(dir.path()).is_empty());
}

/// The projects that are offered, with their tabs.
fn offered(app: &App) -> Vec<SavedTab> {
    let notices = app.core.ui.notices.iter();
    let tabs = notices.filter_map(|notice| match &notice.offer {
        Some(Offer::Open { tab }) => Some(tab.clone()),
        _ => None,
    });
    tabs.collect()
}

/// A session with "a" in front, looked at closely, and "b" behind it; the run was killed while
/// it opened "a". Returns the tab of that.
fn killed_with_a(dir: &Path) -> [SavedTab; 1] {
    let camera = Some(Camera {
        zoom: 2.0,
        x: 30.0,
        y: -40.0,
    });
    let a = SavedTab {
        camera,
        selection: Some("node".into()),
        ..saved("a")
    };
    let session = Session {
        connection: Session::connection(&settings()),
        tabs: vec![a.clone(), saved("b")],
        active: Some("a".into()),
        ..Session::default()
    };
    session.save(dir).unwrap();
    let mut app = connected(again(dir));
    answer(&mut app, "b");
    assert_eq!(written(dir), ["a"]);
    [a]
}

#[test]
fn what_is_held_back_outlasts_every_end_until_it_is_opened() {
    let dir = tempfile::tempdir().unwrap();
    let a = killed_with_a(dir.path());
    // Killed again, with the old session still there; then quit, which saves another; and an app
    // that had to give up.
    let ends: [fn(App); 5] = [
        drop,
        |mut app| app.core.quit(),
        |mut app| app.core.quit(),
        |mut app| app.core.quit_after_failure(),
        drop,
    ];
    for (run, end) in ends.into_iter().enumerate() {
        let mut app = connected(again(dir.path()));
        assert_eq!(app.told(), ["open b"]);
        assert_eq!(app.open(), ["b"]);
        assert_eq!(offered(&app), a, "run {run}");
        assert_eq!(app.core.ui.notices.len(), 1);
        answer(&mut app, "b");
        end(app);
    }

    let mut app = connected(again(dir.path()));
    app.core.act(Action::Reopen(offered(&app).remove(0)), None);
    assert_eq!([app.core.tabs[1].saved()], a, "as it was");
    assert!(offered(&app).is_empty());
    // It is what is being opened now, and may end this run as well.
    assert_eq!(written(dir.path()), ["b", "a"]);
    app.core.quit();
    assert!(!dir.path().join(opening::FILE).exists());
    let app = connected(again(dir.path()));
    assert_eq!(app.open(), ["b", "a"]);
    assert!(app.core.ui.notices.is_empty());
}

#[test]
fn an_offer_that_is_declined_does_not_come_back_and_opens_nothing_either() {
    let dir = tempfile::tempdir().unwrap();
    killed_with_a(dir.path());
    let mut app = connected(again(dir.path()));
    // As the × of its message.
    app.core.ui.notices.clear();
    app.core.act(Action::Decline("a".into()), None);
    // A change of the settings that keeps the connection is no reason to ask again.
    let applied = Message::Applied {
        result: Ok(Applied::Restarted),
        status: Status::default(),
        saved: None,
    };
    app.core.receive(applied, None);
    assert!(offered(&app).is_empty());
    // Killed: the session on disk still has it.
    drop(app);
    let mut app = connected(again(dir.path()));
    assert_eq!(app.open(), ["b"]);
    assert!(app.core.ui.notices.is_empty());
    app.told();
    assert_eq!(covers(&mut app), ["kept cover a", "cover b", "cover c"]);
    app.core.open(listed("a"));
    app.core.quit();
    assert!(!dir.path().join(opening::FILE).exists());
}

fn listed(id: &str) -> ProjectRef {
    ProjectRef {
        project_id: id.into(),
        slug: id.into(),
        name: id.to_uppercase(),
        revision: 1,
    }
}

/// What the library asks for with "a", "b" and "c" in it, when nothing comes of it.
fn covers(app: &mut App) -> Vec<String> {
    app.core.active = None;
    let projects = ["a", "b", "c"].map(listed);
    app.core
        .receive(Message::Projects(Ok(projects.into())), None);
    app.frame();
    let mut asked = Vec::new();
    for project in ["a", "b", "c"] {
        app.frame();
        let told = app.told().into_iter();
        asked.extend(told.filter(|told| told.contains("cover")));
        let answer = Message::Cover {
            project: project.into(),
            cover: None,
            last: true,
        };
        app.core.receive(answer, None);
    }
    asked
}

/// It has the backend read the project and compute its frames.
#[test]
fn the_library_makes_no_cover_of_what_is_held_back() {
    let dir = tempfile::tempdir().unwrap();
    killed_with_a(dir.path());
    let mut app = connected(again(dir.path()));
    app.told();
    assert_eq!(covers(&mut app), ["kept cover a", "cover b", "cover c"]);
    // Another GPU, and a newer revision, change nothing.
    app.core.gpu_replaced();
    assert_eq!(covers(&mut app)[0], "kept cover a");
    app.core.act(Action::Reopen(offered(&app).remove(0)), None);
    app.core.gpu_replaced();
    app.told();
    assert_eq!(covers(&mut app)[0], "cover a", "the user has opened it");
}

#[test]
fn what_is_held_back_is_offered_on_its_own_connection_only() {
    let dir = tempfile::tempdir().unwrap();
    let a = killed_with_a(dir.path());
    let mut app = connected(again(dir.path()));
    assert_eq!(offered(&app), a);
    let switch = |app: &mut App, root: &str| {
        let settings = Settings {
            data_root: Some(root.into()),
            ..Settings::default()
        };
        let applied = Message::Applied {
            result: Ok(Applied::Switched),
            status: Status::default(),
            saved: Some(Box::new(settings)),
        };
        app.core.receive(applied, None);
    };
    switch(&mut app, "/srv/other");
    assert!(app.open().is_empty() && app.core.ui.notices.is_empty());
    // Another project with the same ID is no concern of it.
    app.told();
    assert_eq!(covers(&mut app)[0], "cover a");
    app.core.open(listed("a"));
    switch(&mut app, "/srv/designs");
    assert_eq!(offered(&app), a, "it is back");

    // The next launch may begin elsewhere, and what that was opening is held back there.
    switch(&mut app, "/srv/other");
    app.core.open(listed("b"));
    drop(app);
    let mut app = connected(again(dir.path()));
    assert_eq!(offered(&app), a);
    switch(&mut app, "/srv/other");
    assert_eq!(offered(&app).len(), 1);
    assert_eq!(offered(&app)[0].project, "b");
}
