//! Which tabs of the last session come back. No backend runs: the tests answer in its place.
use super::{tests::App, *};
use crate::{backend::Live, session::SavedTab};

fn on(root: &str) -> Settings {
    Settings {
        data_root: Some(root.into()),
        ..Settings::default()
    }
}

fn session(settings: &Settings) -> Session {
    let tab = |project: &str| SavedTab {
        project: project.into(),
        name: project.to_uppercase(),
        page: "page".into(),
        camera: None,
        selection: None,
    };
    Session {
        connection: Session::connection(settings),
        tabs: vec![tab("a"), tab("gone")],
        active: Some("gone".into()),
        window: None,
    }
}

/// The tabs that are open after a launch with `settings`, on which `saved` was the session.
fn restored(settings: Settings, saved: &Session) -> App {
    let dir = tempfile::tempdir().unwrap();
    saved.save(dir.path()).unwrap();
    let mut app = App::new(&[]);
    let (backend, commands) = Backend::recording();
    app.core = Core::new(backend, dir.path().into(), settings);
    app.commands = commands;
    app.told();
    let status = Status::default();
    let (result, saved) = (Ok(Applied::Switched), None);
    app.core.receive(
        Message::Applied {
            result,
            status,
            saved,
        },
        None,
    );
    app
}

#[test]
fn a_restored_tab_closes_with_a_notice_when_its_project_is_gone() {
    let settings = on("/srv/designs");
    let mut app = restored(settings.clone(), &session(&settings));
    assert_eq!(app.told(), ["open a", "open gone"]);
    assert_eq!(app.open(), ["a", "gone"]);
    assert_eq!(app.core.active, Some(1));
    let lost = |project: &str, code: &str| Message::Live {
        project: project.into(),
        live: Live::Lost(SourceError::new(code, "Lost")),
    };
    app.core.receive(lost("gone", "PROJECT_NOT_FOUND"), None);
    assert_eq!(app.open(), ["a"]);
    assert_eq!(app.told(), ["close gone"]);
    assert_eq!(app.core.active, Some(0));
    let notice = "“GONE” no longer exists; its tab was closed.";
    assert_eq!(app.core.ui.notices, [notice]);
    // Another failure says nothing about the project, and its tab can be reloaded.
    app.core.receive(lost("a", "INVALID_RESPONSE"), None);
    assert_eq!(app.open(), ["a"]);
}

#[test]
fn tabs_come_back_only_on_their_connection_and_only_if_wanted() {
    let settings = on("/srv/designs");
    let mut app = restored(on("/srv/other"), &session(&settings));
    assert!(app.open().is_empty(), "its projects are others");
    assert!(app.told().is_empty());
    let unwanted = Settings {
        restore_session: false,
        ..settings.clone()
    };
    let app = restored(unwanted, &session(&settings));
    assert!(app.open().is_empty());
}
