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
    assert!(!settings.validate_on_load);
    assert!(!dir.path().join(FILE).exists(), "a read writes nothing");
}

#[test]
fn a_file_from_before_the_check_of_projects_reads_as_off() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE), r#"{"restoreSession":false}"#).unwrap();
    let settings = Settings::load(dir.path()).unwrap();
    assert!(!settings.restore_session && !settings.validate_on_load);
    let on = Settings {
        validate_on_load: true,
        ..settings
    };
    on.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()).unwrap(), on);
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

/// The driver that connects has the last word on what a password is.
#[test]
fn a_database_url_is_saved_without_its_password_or_refused() {
    let saved = |url: &str| -> Result<String, String> {
        let dir = tempfile::tempdir().unwrap();
        let secrets = MemorySecrets::default();
        let draft = Draft {
            postgres_url: Some(url.into()),
            ..postgres_draft()
        };
        let target = draft.target(&secrets).map(|_| ());
        let result = draft.commit(dir.path(), &secrets);
        let file = std::fs::read_to_string(dir.path().join(FILE)).unwrap_or_default();
        assert!(!file.contains("hunter"), "{url} is saved: {file}");
        let result = result.map(|settings| {
            let connection = crate::session::Session::connection(&settings);
            assert!(!connection.contains("hunter"), "{url}: {connection}");
            settings.postgres.url
        });
        // What is not saved is not opened either.
        assert_eq!(target, result.clone().map(|_| ()), "{url}");
        result
    };
    let shape = |url: &str| {
        let config: postgres::Config = url.parse().unwrap();
        let text = |text: Option<&str>| text.map(str::to_owned);
        let hosts = config.get_hosts().to_vec();
        let (user, database) = (text(config.get_user()), text(config.get_dbname()));
        (hosts, config.get_ports().to_vec(), user, database)
    };
    for url in [
        // A URL ends the host at these, the driver reads on to the `@`.
        "postgresql://design:123#hunter@db.example/test",
        "postgresql://design:123/hunter@db.example/test",
        "postgresql://design:123?hunter@db.example/test",
        "postgresql://design:/hunter@db.example/test",
        "postgresql://design:?hunter@db.example/test",
        // The driver ends the password at the first `@`.
        "postgresql://design:pass@hunter@db.example/test",
        "postgresql://design:pass@55:1/hunter@db.example/test",
        "postgresql://design:pass@db.example/test?application_name=hunter@2",
        "postgresql://db.example/test?password=hunter@2",
        "postgresql://db.example/test?pass%77ord=hunter2",
        "postgresql://db.example/test?PASSWORD=hunter2",
        "postgresql://db.example/test#password=hunter2",
        "postgresql://db.example/test password=hunter2",
        "host=db.example password=hunter2",
        "postgres:host=db.example password=hunter2",
        "http://design:hunter2@db.example/test",
    ] {
        let error = saved(url).expect_err(url);
        assert!(!error.contains("hunter"), "{error}");
        assert!(!postgres_host(url).contains("hunter"), "{url}");
        if url.starts_with("postgresql://design") {
            let how = error.contains("%23") && error.contains("%40");
            assert!(how, "{url}: {error}");
        }
    }
    for url in [
        "postgresql://design:hunter2@db.example/fagent",
        "postgres://design:hunter2@db.example:5433/fagent?sslmode=require",
        // Encoded, and what needs no encoding for the driver.
        "postgresql://design:12%23hunter%2F%3F%40%25@db.example/fagent",
        "postgresql://design:hunter:2@db.example/fagent",
        "postgresql://design:100%hunter@db.example/fagent",
        "postgresql://design:hunter two@db.example/fagent",
        "postgresql://design:hunter2@[2001:DB8::1]:5433/fagent",
        "postgresql://design:hunter2@one.example,two.example/fagent",
        "postgresql://design:hunter2@one.example:5433,two.example:5434/fagent",
        "postgresql://design:hunter2@%2Fvar%2Frun%2Fpostgresql/fagent",
        "postgresql:///fagent?user=design&host=/var/run/postgresql&password=hunter2",
        "postgresql://db.example/fagent?password=hunter2&user=design",
        "postgresql://design:hunter1@db.example/fagent?password=hunter2",
        "postgresql://db.example/fagent?options=-c%20geqo%3Doff&password=hunter2",
    ] {
        let saved = saved(url).unwrap_or_else(|error| panic!("{url}: {error}"));
        assert_eq!(shape(&saved), shape(url), "{url}");
        let driver: postgres::Config = saved.parse().unwrap();
        assert_eq!(driver.get_password(), None, "{url}");
        assert!(!postgres_host(url).contains("hunter"), "{url}");
    }
}

#[test]
fn no_file_holds_a_password_that_was_typed_into_an_address() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemorySecrets::default();
    let settings = Settings {
        external_url: "https://design:hunter2@viewer.example".into(),
        ..Settings::default()
    };
    let text = || std::fs::read_to_string(dir.path().join(FILE)).unwrap();
    settings.save(dir.path()).unwrap();
    assert!(!text().contains("hunter"), "{}", text());
    let saved = Draft::new(settings).commit(dir.path(), &secrets).unwrap();
    assert!(!text().contains("hunter"), "{}", text());
    assert_eq!(saved, Settings::load(dir.path()).unwrap());

    // A file somebody edited: its password goes no further.
    std::fs::write(
        dir.path().join(FILE),
        r#"{"engine":"postgresql","postgres":{"url":"postgres://design:hunter2@db/x"},
            "externalUrl":"https://design:hunter2@viewer.example"}"#,
    )
    .unwrap();
    let edited = Settings::load(dir.path()).unwrap();
    assert_eq!(edited.postgres.url, "postgres://design@db/x");
    assert_eq!(edited.external_url, "");
}

/// Reads like a keychain and refuses every change.
struct Denied(MemorySecrets);

impl SecretStore for Denied {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        self.0.get(key)
    }
    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        Err("Denied".into())
    }
    fn delete(&self, _: &str) -> Result<(), String> {
        Err("Denied".into())
    }
}

#[test]
fn settings_and_their_secret_are_saved_together_or_not_at_all() {
    let dir = tempfile::tempdir().unwrap();
    let denied = Denied(MemorySecrets::default());
    let refused = |draft: Draft| draft.commit(dir.path(), &denied).unwrap_err();
    // Before the first save there is no file, and there is none after it failed.
    assert_eq!(refused(postgres_draft()), "Denied, so nothing was changed");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

    let file = dir.path().join(FILE);
    let before = r#"{"mcp": {"port": 4000}, "later": 1}"#;
    std::fs::write(&file, before).unwrap();
    let no_password = Draft {
        postgres_url: Some(REDACTED.into()),
        ..postgres_draft()
    };
    let external = Draft {
        viewer_password: Some("open sesame".into()),
        ..Draft::new(Settings {
            mode: Mode::External,
            external_url: "https://viewer.example".into(),
            ..Settings::default()
        })
    };
    for draft in [postgres_draft(), no_password, external] {
        assert_eq!(refused(draft), "Denied, so nothing was changed");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    }
    // Without a typed secret the store is not asked.
    let plain = Draft::new(Settings::default());
    assert!(plain.commit(dir.path(), &denied).is_ok());
}

/// The library keeps its covers and what was opened by this name.
#[test]
fn a_typed_database_has_its_own_name_before_it_is_saved() {
    use crate::session::Session;
    let running = Settings {
        engine: Engine::Postgresql,
        postgres: PostgresSettings {
            url: "postgresql://design@one.example/fagent".into(),
            ..PostgresSettings::default()
        },
        ..Settings::default()
    };
    let draft = Draft {
        postgres_url: Some("postgresql://design:hunter2@two.example/fagent".into()),
        ..Draft::new(running.clone())
    };
    let saved = draft.saved().unwrap();
    assert_eq!(saved.postgres.url, "postgresql://design@two.example/fagent");
    let name = Session::connection(&saved);
    assert_ne!(name, Session::connection(&running));
    let dir = tempfile::tempdir().unwrap();
    let committed = draft.commit(dir.path(), &MemorySecrets::default()).unwrap();
    assert_eq!(name, Session::connection(&committed));
}
