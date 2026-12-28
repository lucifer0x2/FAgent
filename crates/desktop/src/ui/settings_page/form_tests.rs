use super::*;
use crate::{lod::Preset, login::State};

const HOME: &str = "/srv/people/someone";

fn form(settings: &Settings) -> SettingsForm {
    SettingsForm::with_folders(
        settings,
        State::Off,
        Section::Connection,
        Some(HOME.into()),
        Some(Path::new(HOME).join(".fagent")),
    )
}

fn root(text: &str, saved: &Settings) -> Result<Option<PathBuf>, String> {
    let mut form = form(saved);
    form.data_root = text.into();
    form.draft(saved).map(|draft| draft.settings.data_root)
}

#[test]
fn the_data_folder_reads_and_shows_the_home_directory_as_a_tilde() {
    let saved = Settings::default();
    assert_eq!(form(&saved).data_root, "~/.fagent");
    // The default stays unsaved however it is written, and so does an empty field.
    for text in [
        "~/.fagent",
        " ~/.fagent/ ",
        "/srv/people/someone/.fagent",
        "",
    ] {
        assert_eq!(root(text, &saved), Ok(None), "{text:?}");
    }
    assert_eq!(
        root("~/designs", &saved),
        Ok(Some("/srv/people/someone/designs".into()))
    );
    assert_eq!(
        root("/srv/designs", &saved),
        Ok(Some("/srv/designs".into()))
    );
    for text in ["designs", "~other/designs"] {
        assert!(root(text, &saved).is_err(), "{text:?}");
    }

    let custom = Settings {
        data_root: Some("/srv/people/someone/designs".into()),
        ..Settings::default()
    };
    let mut form = form(&custom);
    assert_eq!(form.data_root, "~/designs");
    assert_eq!(form.draft(&custom).unwrap().settings, custom);
    form.choose_folder(Path::new("/srv/people/someone/other"));
    assert_eq!(form.data_root, "~/other");
    assert_eq!(form.folder(), Path::new("/srv/people/someone/other"));
    // What is half typed is no place to start a dialog from.
    form.data_root = "oth".into();
    assert_eq!(form.folder(), Path::new("/srv/people/someone/.fagent"));
}

/// A field cannot show every name, and what is typed is trimmed.
#[test]
fn a_folder_that_was_picked_is_the_one_that_opens() {
    let saved = Settings::default();
    let mut form = form(&saved);
    let folder = Path::new("/srv/people/someone/Designs ");
    form.choose_folder(folder);
    let custom = form.draft(&saved).unwrap().settings;
    assert_eq!(custom.data_root.as_deref(), Some(folder));
    assert_eq!(form.folder(), folder);
    // So is one that is saved, until it is edited.
    let mut form = self::form(&custom);
    assert_eq!(form.draft(&custom).unwrap().settings, custom);
    form.data_root.push_str("2 ");
    let typed = form.draft(&custom).unwrap().settings.data_root;
    assert_eq!(typed, Some("/srv/people/someone/Designs 2".into()));
}

/// Both folders are looked up on their disk for it, which may be a network volume.
#[cfg(unix)]
#[test]
fn the_folders_are_compared_once_for_every_change() {
    let dir = tempfile::tempdir().unwrap();
    let (root, link) = (dir.path().join("root"), dir.path().join("link"));
    std::fs::create_dir(&root).unwrap();
    let saved = Settings {
        data_root: Some(root.clone()),
        ..Settings::default()
    };
    let mut form = form(&saved);
    form.choose_folder(&link);
    let closes = |note: String| note.contains("will close");
    assert!(closes(form.note(&saved, 1)));
    std::os::unix::fs::symlink(&root, &link).unwrap();
    assert!(closes(form.note(&saved, 1)), "it was not looked up again");
    form.port = "4000".into();
    assert!(!closes(form.note(&saved, 1)));
    // The press on Apply does not go by an old answer.
    std::fs::remove_file(&link).unwrap();
    assert!(!closes(form.note(&saved, 1)));
    assert!(form.submit(&saved, 1).is_none(), "it asks");
    assert!(closes(form.note(&saved, 1)));
}

#[test]
fn an_unchanged_form_is_the_saved_settings_with_the_boards_level_of_detail() {
    let saved = Settings::default();
    let form = form(&saved);
    // Changed in the zoom menu after the page opened.
    let other = Preset::ALL.into_iter().find(|p| *p != saved.detail);
    let now = Settings {
        detail: other.unwrap(),
        ..saved
    };
    let draft = form.draft(&now).unwrap();
    assert_eq!(draft.settings, now);
    assert!(draft.postgres_url.is_none() && draft.viewer_password.is_none());
}

#[test]
fn only_fields_on_the_page_can_stop_an_apply() {
    let saved = Settings::default();
    let mut form = form(&saved);
    form.port = "70000".into();
    form.limits[0] = "many".into();
    assert!(form.draft(&saved).err().unwrap().contains("port"));
    // The database test does not need the port, and SQLite no limits.
    assert_eq!(form.connection(&saved).unwrap().settings, saved);
    form.settings.engine = Engine::Postgresql;
    let error = form.connection(&saved).err().unwrap();
    assert_eq!(error, "Connections must be a number from 1 to 32");
    form.limits[0] = "8".into();
    form.limits[2] = "9000".into();
    let postgres = form.connection(&saved).unwrap().settings.postgres;
    assert_eq!(
        (postgres.pool_size, postgres.statement_timeout_ms),
        (8, 9000)
    );
    form.data_root = "relative".into();
    form.settings.mode = Mode::External;
    form.settings.external_url = " https://viewer.example.com ".into();
    let draft = form.draft(&saved).unwrap().settings;
    assert_eq!(draft.external_url, "https://viewer.example.com");
    assert_eq!((draft.mcp, draft.data_root), (saved.mcp, None));
}

#[test]
fn typed_secrets_are_sent_only_when_they_apply() {
    let mut saved = Settings {
        engine: Engine::Postgresql,
        ..Settings::default()
    };
    saved.postgres.url = "postgresql://design@db/fagent".into();
    let mut form = form(&saved);
    // The saved URL without its password is not a new one: the stored password stays in use.
    assert!(form.draft(&saved).unwrap().postgres_url.is_none());
    let typed = "postgresql://design:typed@db/fagent";
    form.postgres_url = format!(" {typed} ");
    form.viewer_password = "typed".into();
    let draft = form.draft(&saved).unwrap();
    assert_eq!(draft.postgres_url.as_deref(), Some(typed));
    assert!(draft.viewer_password.is_none(), "for another mode");
    form.settings.mode = Mode::External;
    let draft = form.draft(&saved).unwrap();
    assert_eq!(draft.viewer_password.as_deref(), Some("typed"));
    assert!(draft.postgres_url.is_none(), "for another mode");
}

#[test]
fn closing_tabs_needs_a_second_press_on_the_same_change() {
    let saved = Settings::default();
    let mut form = form(&saved);
    let quiet = form.note(&saved, 2);
    assert!(quiet.starts_with("Closing the window keeps FAgent running"));
    form.settings.mode = Mode::External;
    form.settings.external_url = "http://127.0.0.1:4000".into();
    assert_eq!(
        form.note(&saved, 2),
        "Switching servers will close both project tabs after confirmation."
    );
    assert_eq!(form.note(&saved, 0), quiet, "nothing to close");

    assert!(form.submit(&saved, 2).is_none());
    assert_eq!(
        form.note(&saved, 2),
        "Switching servers will close 2 project tabs."
    );
    // Another server than the one asked about: the question starts again.
    form.settings.external_url = "http://127.0.0.1:5000".into();
    form.note(&saved, 2);
    assert!(!form.is_confirming());
    assert!(form.submit(&saved, 1).is_none());
    assert_eq!(
        form.note(&saved, 1),
        "Switching servers will close 1 project tab."
    );
    form.keep_tabs();
    assert!(!form.is_confirming());

    assert!(form.submit(&saved, 3).is_none());
    let sent = form.submit(&saved, 3).expect("the second press sends it");
    assert_eq!(sent.draft.settings.external_url, "http://127.0.0.1:5000");
    assert!(form.is_applying());
    form.failed("No answer".into(), Vec::new());
    assert!(!form.is_applying() && !form.is_confirming());

    form.settings = saved.clone();
    form.data_root = "/srv/designs".into();
    assert_eq!(
        form.note(&saved, 3),
        "Changing the database will close all 3 project tabs after confirmation."
    );
}

#[test]
fn a_change_that_keeps_the_tabs_is_sent_at_once_with_the_login_switch() {
    let saved = Settings::default();
    let mut form = form(&saved);
    form.settings.mcp.enabled = true;
    let sent = form.submit(&saved, 2).unwrap();
    assert!(sent.draft.settings.mcp.enabled);
    assert_eq!(sent.login, None, "unchanged");
    form.failed(String::new(), Vec::new());
    form.launch_at_login = true;
    assert_eq!(form.submit(&saved, 2).unwrap().login, Some(true));
}

#[test]
fn an_answer_for_a_port_that_was_edited_is_dropped() {
    let mut form = form(&Settings::default());
    let answer = || Test::Port {
        ok: false,
        text: "Port 3847 is in use by FAgent 0.1.0".into(),
    };
    let (first, running) = Tested::start();
    form.port_test = running;
    form.port_test = Tested::No;
    form.tested(first, answer());
    assert_eq!(form.port_test, Tested::No);
    // Also when the new port is being tested already.
    let (second, running) = Tested::start();
    form.port_test = running;
    form.tested(first, answer());
    assert_eq!(form.port_test, Tested::Running(second));
    form.tested(second, answer());
    assert!(form.port_test.held_by_fagent());
}

#[test]
fn an_address_left_behind_in_the_other_mode_is_saved_only_when_it_is_one() {
    let saved = Settings {
        external_url: "https://viewer.example".into(),
        ..Settings::default()
    };
    let mut form = form(&saved);
    for typed in [
        "https://design:hunter2@viewer.example",
        "https://viewer.example/?password=hunter2",
        "viewer.exa",
    ] {
        form.settings.mode = Mode::External;
        form.settings.external_url = typed.into();
        // On the page it is an error of the Apply; behind it, it never stops one.
        assert_eq!(form.draft(&saved).unwrap().settings.external_url, typed);
        form.settings.mode = Mode::Local;
        assert_eq!(form.draft(&saved).unwrap().settings, saved, "{typed}");
    }
    form.settings.external_url = "http://127.0.0.1:4000".into();
    let draft = form.draft(&saved).unwrap();
    assert_eq!(draft.settings.external_url, "http://127.0.0.1:4000");
    form.settings.external_url.clear();
    assert_eq!(form.draft(&saved).unwrap().settings.external_url, "");
}

#[test]
fn a_section_of_local_mode_opens_there() {
    let saved = Settings {
        mode: Mode::External,
        external_url: "https://viewer.example".into(),
        ..Settings::default()
    };
    let open = |section| {
        let home = Some(HOME.into());
        SettingsForm::with_folders(&saved, State::Off, section, home, None)
    };
    for section in [Section::Mcp, Section::Database] {
        let mut form = open(section);
        assert_eq!(
            (form.settings.mode, form.scroll),
            (Mode::Local, Some(section))
        );
        // The page was open already, in the other mode.
        form.settings.mode = Mode::External;
        form.scroll = None;
        form.focus(section);
        assert_eq!(
            (form.settings.mode, form.scroll),
            (Mode::Local, Some(section))
        );
        // An Apply that runs is what the page shows.
        form.settings.mode = Mode::External;
        form.scroll = None;
        form.wait();
        form.focus(section);
        assert_eq!((form.settings.mode, form.scroll), (Mode::External, None));
    }
    assert_eq!(open(Section::Connection).settings.mode, Mode::External);
}
