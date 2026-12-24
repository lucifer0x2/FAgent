//! C4: the in-process server over PostgreSQL, from settings with the password in the secret
//! store. Runs only against a disposable database (`scripts/task19-check.sh`).
#[allow(dead_code)]
mod support;

use fagent_desktop::{
    secrets::MemorySecrets,
    service::{test_database, Applied, DatabaseReport, DatabaseTarget, Target},
    settings::{Draft, Engine, Settings},
    source::Change,
};
use fagent_server::embed::PostgresProbe;
use support::{next, service, Mcp};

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

    let drop_schema = format!("DROP SCHEMA {schema} CASCADE");
    tokio::task::spawn_blocking(move || {
        let mut admin = postgres::Client::connect(&url, postgres::NoTls).unwrap();
        admin.batch_execute(&drop_schema).unwrap();
    })
    .await
    .unwrap();
}
