use super::*;
use crate::secrets::MemorySecrets;

const FULL: &str = "postgresql://design:hunter2-secret@db.example:5433/fagent?application_name=x";
const REDACTED: &str = "postgresql://design@db.example:5433/fagent?application_name=x";

fn postgres_draft() -> Draft {
    Draft {
        postgres_url: Some(FULL.into()),
        settings: Settings {
            engine: Engine::Postgresql,
            ..Settings::default()
        },
        ..Draft::default()
    }
}

#[test]
fn first_run_is_local_sqlite_with_mcp_off() {
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings::load(dir.path()).unwrap();
    assert_eq!(settings, Settings::default());
    assert_eq!(settings.mode, Mode::Local);
    assert_eq!(settings.engine, Engine::Sqlite);
    assert!(!settings.mcp.enabled && settings.restore_session);
    assert!(!dir.path().join(FILE).exists(), "a read writes nothing");
}

#[test]
fn passwords_are_removed_from_every_place_a_url_can_hold_them() {
    assert_eq!(redact_postgres(FULL).unwrap(), (REDACTED.into(), true));
    for (url, redacted) in [
        (
            "postgres://db/fagent?password=hunter2&sslmode=require",
            "postgres://db/fagent?sslmode=require",
        ),
        (
            "postgres://db/fagent?password=hunter2",
            "postgres://db/fagent",
        ),
    ] {
        assert_eq!(redact_postgres(url).unwrap(), (redacted.into(), true));
    }
    assert_eq!(redact_postgres(REDACTED).unwrap(), (REDACTED.into(), false));
    for bad in ["host=db password=hunter2", "http://db/fagent", ""] {
        let error = redact_postgres(bad).unwrap_err();
        assert!(!error.contains("hunter2"), "{error}");
    }
    assert_eq!(postgres_host(FULL), "db.example:5433");
}

#[test]
fn the_settings_file_never_holds_a_secret_and_the_target_gets_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemorySecrets::default();
    let saved = postgres_draft().commit(dir.path(), &secrets).unwrap();
    let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
    assert!(!text.contains("hunter2"), "{text}");
    assert_eq!(saved.postgres.url, REDACTED);
    let loaded = Settings::load(dir.path()).unwrap();
    assert_eq!(loaded, saved);

    let url = |settings: Settings| match Draft::new(settings).target(&secrets).unwrap() {
        Target::Local {
            database: DatabaseTarget::Postgres { config, .. },
            mcp: None,
        } => config.url,
        _ => panic!("expected PostgreSQL"),
    };
    assert_eq!(url(loaded.clone()), FULL);
    // A file edited to name another host must not receive the stored password.
    let mut moved = loaded;
    moved.postgres.url = "postgresql://design@elsewhere.example/fagent".into();
    assert_eq!(url(moved.clone()), moved.postgres.url);
}

#[test]
fn a_viewer_password_belongs_to_one_origin() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemorySecrets::default();
    let external = |url: &str| Settings {
        mode: Mode::External,
        external_url: url.into(),
        ..Settings::default()
    };
    let password = |url: &str| match Draft::new(external(url)).target(&secrets).unwrap() {
        Target::External { password, .. } => password,
        _ => panic!("expected an external target"),
    };
    let draft = Draft {
        viewer_password: Some("open sesame".into()),
        ..Draft::new(external("https://one.example/"))
    };
    draft.commit(dir.path(), &secrets).unwrap();
    let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
    assert!(!text.contains("sesame"), "{text}");
    assert_eq!(
        password("https://one.example").as_deref(),
        Some("open sesame")
    );
    assert_eq!(password("https://two.example"), None);
    // An empty password typed by the user removes the stored one.
    let clear = Draft {
        viewer_password: Some(String::new()),
        ..Draft::new(external("https://one.example"))
    };
    clear.commit(dir.path(), &secrets).unwrap();
    assert_eq!(password("https://one.example"), None);
}

#[test]
fn a_broken_file_is_an_error_not_a_silent_reset() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE), "{").unwrap();
    assert!(Settings::load(dir.path()).is_err());
    std::fs::write(
        dir.path().join(FILE),
        r#"{"mcp":{"enabled":true},"later":1}"#,
    )
    .unwrap();
    let settings = Settings::load(dir.path()).unwrap();
    assert!(settings.mcp.enabled && settings.mcp.port == DEFAULT_PORT);
}

#[test]
fn tabs_close_exactly_when_another_database_or_server_opens() {
    let dir = tempfile::tempdir().unwrap();
    let local = Settings {
        data_root: Some(dir.path().join("a")),
        ..Settings::default()
    };
    let switches = |running: &Settings, change: &dyn Fn(&mut Draft)| {
        let mut draft = Draft::new(running.clone());
        change(&mut draft);
        draft.switches(running)
    };
    // MCP, its port and what belongs to the app only keep the tabs.
    assert!(!switches(&local, &|draft| {
        draft.settings.mcp.enabled = true;
        draft.settings.mcp.port = 4000;
        draft.settings.restore_session = false;
    }));
    let other = dir.path().join("b");
    assert!(switches(&local, &|draft| draft.settings.data_root =
        Some(other.clone())));
    assert!(switches(&local, &|draft| draft.settings.engine = Engine::Postgresql));
    assert!(switches(&local, &|draft| draft.settings.mode = Mode::External));

    let postgres = Settings {
        engine: Engine::Postgresql,
        ..local.clone()
    };
    assert!(!switches(&postgres, &|_| {}));
    assert!(switches(&postgres, &|draft| draft.postgres_url = Some(FULL.into())));
    assert!(switches(&postgres, &|draft| draft
        .settings
        .postgres
        .pool_size += 1));

    let external = Settings {
        mode: Mode::External,
        external_url: "http://127.0.0.1:3847".into(),
        ..local
    };
    // The same origin, written differently.
    assert!(!switches(&external, &|draft| draft.settings.external_url =
        "http://127.0.0.1:3847/".into()));
    assert!(switches(&external, &|draft| draft.settings.external_url =
        "http://127.0.0.1:4000".into()));
    assert!(switches(&external, &|draft| draft.viewer_password =
        Some("typed".into())));
}
