//! Storage probes of the embedding API write nothing: no data root, lock file, project, schema
//! or table appears, and a root the host has open is answered from its live `Storage`.
use fagent_server::embed::{
    probe_postgres, probe_sqlite, PostgresProbe, SqliteProbe, StorageOptions,
};
use fagent_storage::{DatabaseSchema, PostgresConfig, Store};
use std::{fs, net::TcpListener, path::Path, time::Duration};

/// Every path under `root`, so a probe that created anything shows up as a difference.
fn listing(root: &Path) -> Vec<std::path::PathBuf> {
    let mut entries = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path.clone());
            }
            entries.push(path);
        }
    }
    entries.sort();
    entries
}

#[test]
fn sqlite_probe_reports_missing_available_locked_and_this_apps_root() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("data");
    assert_eq!(probe_sqlite(&root, None).unwrap(), SqliteProbe::Missing);
    assert!(
        listing(parent.path()).is_empty(),
        "the probe created the root"
    );

    let options = StorageOptions::Sqlite {
        data_root: root.clone(),
    };
    assert_eq!(options.data_root(), root);
    let storage = options.open().unwrap();
    storage.create_project("alpha", "Alpha").unwrap();
    // The host's own root: answered from the live storage, through any spelling of the path.
    for path in [root.clone(), root.join("."), root.join("alpha").join("..")] {
        assert_eq!(
            probe_sqlite(&path, Some((&options, &storage))).unwrap(),
            SqliteProbe::InUseByThisApp { projects: 1 },
            "{}",
            path.display()
        );
    }
    // Without the live storage the same root is owned by another backend.
    let open = listing(&root);
    assert_eq!(probe_sqlite(&root, None).unwrap(), SqliteProbe::Locked);
    assert_eq!(listing(&root), open);
    // Another root is probed on disk even while this one is open.
    let other = parent.path().join("other");
    assert_eq!(
        probe_sqlite(&other, Some((&options, &storage))).unwrap(),
        SqliteProbe::Missing
    );
    drop(storage);
    // Closing the storage removed its WAL files; from here on nothing may change.
    let before = listing(&root);
    assert_eq!(
        probe_sqlite(&root, None).unwrap(),
        SqliteProbe::Available { projects: 1 }
    );
    assert_eq!(listing(&root), before, "a probe wrote into the root");
    assert!(!other.exists());
    // The probes left the root openable.
    assert_eq!(
        Store::open(&root).unwrap().list_projects().unwrap().len(),
        1
    );
}

#[test]
fn postgres_probe_errors_are_bounded_and_never_echo_the_url() {
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut config = PostgresConfig::new(format!(
        "host=127.0.0.1 port={port} user=SECRET_USER password=DO_NOT_ECHO dbname=d sslmode=disable"
    ));
    config.connect_timeout = Duration::from_millis(300);
    config.operation_timeout = Duration::from_secs(2);
    let error = probe_postgres(&config).unwrap_err();
    assert_eq!(error.code, "STORAGE_UNAVAILABLE");
    assert!(!error.to_string().contains("DO_NOT_ECHO"));
    let invalid = PostgresConfig::new("host=127.0.0.1 password=DO_NOT_ECHO unknown=1");
    let error = probe_postgres(&invalid).unwrap_err();
    assert_eq!(error.code, "VALIDATION_FAILED");
    assert!(!error.to_string().contains("DO_NOT_ECHO"));
}

/// Relations in `schema`, read through a separate connection, to show what a probe left behind.
fn relations(client: &mut postgres::Client, schema: &str) -> (bool, i64) {
    let exists = client
        .query_opt("SELECT 1 FROM pg_namespace WHERE nspname=$1", &[&schema])
        .unwrap()
        .is_some();
    let count: i64 = client
        .query_one(
            "SELECT count(*) FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname=$1",
            &[&schema],
        )
        .unwrap()
        .get(0);
    (exists, count)
}

#[test]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
fn postgres_probe_reports_uninitialized_then_ready_and_creates_nothing() {
    let url = std::env::var("TASK19_POSTGRES_URL")
        .expect("run scripts/task19-check.sh: fresh real PostgreSQL required");
    // A schema of its own keeps this test apart from others sharing the database.
    let name = format!("probe_{}", uuid::Uuid::new_v4().simple());
    let mut config = PostgresConfig::new(url.clone());
    config.schema = DatabaseSchema::parse(&name).unwrap();
    let mut admin = postgres::Client::connect(&url, postgres::NoTls).unwrap();

    let PostgresProbe::Uninitialized {
        server_version,
        schema_exists: false,
    } = probe_postgres(&config).unwrap()
    else {
        panic!("expected an uninitialized database");
    };
    assert!(!server_version.is_empty());
    assert_eq!(
        relations(&mut admin, &name),
        (false, 0),
        "the probe created the schema"
    );

    // An existing but empty schema is still uninitialized and stays empty.
    admin
        .batch_execute(&format!("CREATE SCHEMA {name}"))
        .unwrap();
    assert!(matches!(
        probe_postgres(&config).unwrap(),
        PostgresProbe::Uninitialized {
            schema_exists: true,
            ..
        }
    ));
    assert_eq!(relations(&mut admin, &name), (true, 0));

    // Opening initializes the schema, as fagent-server does; the probe then reports it ready.
    let tmp = tempfile::tempdir().unwrap();
    let options = StorageOptions::Postgres {
        config: config.clone(),
        data_root: tmp.path().to_path_buf(),
    };
    let storage = options.open().unwrap();
    let initialized = relations(&mut admin, &name);
    assert!(matches!(
        probe_postgres(&config).unwrap(),
        PostgresProbe::Ready { projects: 0, .. }
    ));
    storage.create_project("probed", "Probed").unwrap();
    assert!(matches!(
        probe_postgres(&config).unwrap(),
        PostgresProbe::Ready { projects: 1, .. }
    ));
    assert_eq!(relations(&mut admin, &name), initialized);
    assert_eq!(storage.list_projects().unwrap().len(), 1);
    assert!(
        listing(tmp.path()).is_empty(),
        "PostgreSQL wrote into the data root"
    );
    drop(storage);
    admin
        .batch_execute(&format!("DROP SCHEMA {name} CASCADE"))
        .unwrap();
}
