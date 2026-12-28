//! C4: the in-process server over PostgreSQL, from settings with the password in the secret
//! store. Runs only against a disposable database (`scripts/task19-check.sh`).
#[allow(dead_code)]
mod support;

use fagent_desktop::{
    backend::{Backend, Command, Message, Notify},
    covers::{
        cache::{Cache, Key},
        Request,
    },
    secrets::{MemorySecrets, SecretStore},
    service::{test_database, Applied, ApplyError, DatabaseReport, DatabaseTarget, Status, Target},
    session::Session,
    settings::{Draft, Engine, Settings},
    source::Change,
};
use fagent_server::embed::PostgresProbe;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};
use support::{free_port, next, service, Mcp};

fn drop_schema(url: &str, schema: &str) {
    let mut admin = postgres::Client::connect(url, postgres::NoTls).unwrap();
    let sql = format!("DROP SCHEMA {schema} CASCADE");
    admin.batch_execute(&sql).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
async fn postgres_from_settings_is_tested_read_only_then_serves_the_viewer() {
    let url = std::env::var("TASK19_POSTGRES_URL")
        .expect("run scripts/task19-check.sh: fresh real PostgreSQL required");
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemorySecrets::default();
    let mut settings = Settings {
        engine: Engine::Postgresql,
        data_root: Some(dir.path().join("inbox")),
        ..Settings::default()
    };
    settings.postgres.schema = format!("desktop_{}", std::process::id());
    let schema = settings.postgres.schema.clone();
    let draft = Draft {
        postgres_url: Some(url.clone()),
        ..Draft::new(settings)
    };
    let database = |target: Target| match target {
        Target::Local { database, .. } => database,
        Target::External { .. } => unreachable!(),
    };
    let target = database(draft.target(&secrets).unwrap());
    for _ in 0..2 {
        // The second answer proves that the first test created nothing.
        let report = test_database(&target, None).await;
        assert!(
            matches!(
                report,
                DatabaseReport::Postgres(PostgresProbe::Uninitialized {
                    schema_exists: false,
                    ..
                })
            ),
            "{report}"
        );
    }

    // Saved without the password, and complete again from the secret store.
    let config = dir.path().join("config");
    let saved = draft.commit(&config, &secrets).unwrap();
    let password = url
        .split(':')
        .nth(2)
        .and_then(|rest| rest.split('@').next());
    if let Some(password) = password.filter(|password| !password.is_empty()) {
        let file = std::fs::read_to_string(config.join("desktop.json")).unwrap();
        assert!(!file.contains(password), "the password was written");
    }
    let DatabaseTarget::Postgres {
        config: target,
        root,
    } = database(Draft::new(saved).target(&secrets).unwrap())
    else {
        panic!("expected PostgreSQL");
    };
    assert_eq!(target.url, url);
    let target = DatabaseTarget::Postgres {
        config: target,
        root,
    };

    let mut service = service();
    let local = |mcp| Target::Local {
        database: target.clone(),
        mcp,
    };
    assert_eq!(service.apply(local(Some(0))).await, Ok(Applied::Switched));
    let status = service.status();
    let shown = status.database.unwrap();
    assert!(
        shown.starts_with("PostgreSQL ") && !shown.contains('@'),
        "{shown}"
    );
    let mcp = Mcp::connect(&service).await;
    let project = mcp.project("postgres").await;
    let source = service.source().unwrap();
    let revision = source.projects().await.unwrap()[0].revision;
    let mut changes = source.follow(&project, revision);
    let edited = mcp.edit(&project, "#abcdef").await;
    assert_eq!(next(&mut changes).await, Change::Revision(edited));
    let report = test_database(&target, None).await;
    assert!(
        matches!(
            report,
            DatabaseReport::Postgres(PostgresProbe::Ready { projects: 1, .. })
        ),
        "{report}"
    );
    assert_eq!(service.apply(local(None)).await, Ok(Applied::Restarted));
    service.close().await;

    tokio::task::spawn_blocking(move || drop_schema(&url, &schema))
        .await
        .unwrap();
}

/// A keychain the user can refuse.
#[derive(Default)]
struct Asked {
    kept: MemorySecrets,
    refuse: AtomicBool,
}

impl SecretStore for Asked {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        self.kept.get(key)
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        if self.refuse.load(Ordering::Relaxed) {
            return Err("Denied".into());
        }
        self.kept.set(key, value)
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        self.kept.delete(key)
    }
}

/// Two connections with the same project IDs and revisions must not share covers, from the
/// first one on: the database that was just typed gives them their name.
#[test]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
fn a_typed_database_has_its_own_covers_and_needs_the_keychain() {
    let url = std::env::var("TASK19_POSTGRES_URL")
        .expect("run scripts/task19-check.sh: fresh real PostgreSQL required");
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let (sender, messages) = mpsc::channel();
    let sender = Mutex::new(sender);
    let notify: Notify = Arc::new(move |message| {
        let _ = sender.lock().unwrap().send(message);
    });
    let secrets = Arc::new(Asked::default());
    let mut backend = Backend::spawn(service(), secrets.clone(), config.clone(), notify).unwrap();
    let applied = |command: Command| -> (Result<Applied, ApplyError>, Status) {
        backend.send(command);
        loop {
            match messages.recv_timeout(Duration::from_secs(20)).unwrap() {
                Message::Applied { result, status, .. } => return (result, status),
                Message::Rejected(message) => panic!("{message}"),
                _ => {}
            }
        }
    };

    let mut settings = Settings {
        data_root: Some(dir.path().join("sqlite")),
        ..Settings::default()
    };
    let (result, before) = applied(Command::Start(Box::new(Draft::new(settings.clone()))));
    assert_eq!(result, Ok(Applied::Switched));
    settings.engine = Engine::Postgresql;
    settings.postgres.schema = format!("desktop_covers_{}", std::process::id());
    (settings.mcp.enabled, settings.mcp.port) = (true, free_port());
    let schema = settings.postgres.schema.clone();
    let typed = |settings: &Settings, url: &str| {
        Command::Apply(Box::new(Draft {
            postgres_url: Some(url.to_owned()),
            ..Draft::new(settings.clone())
        }))
    };
    // The database opens and is let go of again, and SQLite never stopped.
    secrets.refuse.store(true, Ordering::Relaxed);
    let (result, status) = applied(typed(&settings, &url));
    let refused = "Denied, so nothing was changed";
    assert_eq!(result, Err(ApplyError::NotSaved(refused.into())));
    assert_eq!(status, before);
    assert!(!config.join("desktop.json").exists());
    secrets.refuse.store(false, Ordering::Relaxed);

    let agent = tokio::runtime::Runtime::new().unwrap();
    let cache = Cache::new(&config);
    let mut project = None;
    for url in [url.clone(), format!("{url}?connect_timeout=9")] {
        let (result, status) = applied(typed(&settings, &url));
        assert_eq!(result, Ok(Applied::Switched));
        // As the next launch reads it.
        settings = Settings::load(&config).unwrap();
        let project = project.get_or_insert_with(|| {
            let mcp = agent.block_on(Mcp::at(&status.mcp_url().unwrap()));
            agent.block_on(mcp.project("covered"))
        });
        let key = Key::new(&Session::connection(&settings), project);
        assert!(cache.read(&key).is_none(), "nothing was drawn here yet");
        backend.send(Command::Cover(Request {
            project: project.clone(),
            revision: 1,
            shown: None,
            kept_only: false,
        }));
        loop {
            let message = messages.recv_timeout(Duration::from_secs(20)).unwrap();
            if matches!(message, Message::Cover { last: true, .. }) {
                break;
            }
        }
        assert!(cache.read(&key).is_some(), "drawn under its own name");
    }
    backend.send(Command::Quit);
    backend.join();
    drop_schema(&url, &schema);
}
