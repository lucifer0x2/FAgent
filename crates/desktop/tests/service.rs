//! The deployment cases C0, C1, C2 and C5 and the locked data root, on temporary roots.
#[allow(dead_code)]
mod support;

use fagent_desktop::{
    service::{test_database, test_port, Applied, ApplyError, DatabaseReport, Status, Target},
    source::{Change, SnapshotRead},
};
use fagent_server::embed::{PortStatus, SqliteProbe};
use fagent_storage::Store;
use futures_util::StreamExt;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use support::{free_port, local, next, service, started, Mcp};

/// C0 → C1 → C0 → C5: every MCP change keeps the one storage and its node memory.
#[tokio::test(flavor = "multi_thread")]
async fn mcp_changes_restart_the_app_state_over_the_same_storage() {
    let root = tempfile::tempdir().unwrap();
    let mut service = started(root.path(), None).await;
    let status = service.status();
    assert_eq!(status.mode, "Local");
    assert_eq!(status.database.as_deref(), Some("SQLite"));
    assert_eq!(status.listener, None, "MCP is off by default");

    // C1: an agent writes through /mcp and the in-process viewer sees it.
    let port = free_port();
    let applied = service.apply(local(root.path(), Some(port))).await;
    assert_eq!(applied, Ok(Applied::Restarted));
    let origin = format!("http://127.0.0.1:{port}");
    assert_eq!(service.status().listener.as_deref(), Some(&*origin));
    let mcp = Mcp::connect(&service).await;
    let project = mcp.project("shared").await;
    let viewer = service.source().unwrap();
    let revision = viewer.projects().await.unwrap()[0].revision;
    assert!(matches!(
        viewer.snapshot(&project, None).await.unwrap(),
        SnapshotRead::Snapshot { .. }
    ));
    let loads = service.storage().unwrap().1.memory_stats().memory.loads;
    assert!(
        loads <= 1,
        "one load per project for MCP and the viewer: {loads}"
    );
    let mut changes = viewer.follow(&project, revision);
    let edited = mcp.edit(&project, "#00ff00").await;
    assert_eq!(next(&mut changes).await, Change::Revision(edited));

    // Off: the port closes, the followers end and the viewer keeps working.
    let applied = service.apply(local(root.path(), None)).await;
    assert_eq!(applied, Ok(Applied::Restarted));
    assert_eq!(changes.next().await, None);
    let closed = tokio::net::TcpStream::connect(("127.0.0.1", port)).await;
    assert!(closed.is_err(), "the port is closed");
    let viewer = service.source().unwrap();
    assert_eq!(viewer.projects().await.unwrap()[0].revision, edited);

    // C5: another port. A tab that follows from its last revision misses nothing.
    let other = free_port();
    let applied = service.apply(local(root.path(), Some(other))).await;
    assert_eq!(applied, Ok(Applied::Restarted));
    let mut changes = service.source().unwrap().follow(&project, revision);
    assert_eq!(next(&mut changes).await, Change::Revision(edited));
    let mcp = Mcp::connect(&service).await;
    let later = mcp.edit(&project, "#0000ff").await;
    assert_eq!(next(&mut changes).await, Change::Revision(later));
    let stats = service.storage().unwrap().1.memory_stats();
    assert_eq!(stats.memory.loads, loads, "the node memory was kept");
    let same = service.apply(local(root.path(), Some(other))).await;
    assert_eq!(same, Ok(Applied::Unchanged));
}

/// Every tab is closed and no agent works: idle projects still leave the RAM, with and without
/// a listener, and one timer runs at a time.
#[tokio::test]
async fn node_memory_is_swept_once_a_minute_with_mcp_on_and_off() {
    let root = tempfile::tempdir().unwrap();
    let mut service = started(root.path(), None).await;
    let mut before = 0;
    for mcp in [None, Some(0), None] {
        let applied = service.apply(local(root.path(), mcp)).await;
        assert!(applied.is_ok(), "{applied:?}");
        // Only while nothing but timers runs: a stopping listener waits for real time.
        tokio::time::pause();
        tokio::time::sleep(Duration::from_secs(5 * 60 + 30)).await;
        tokio::time::resume();
        let storage = service.storage().unwrap().1;
        let sweeps = storage.memory_stats().memory.sweeps;
        assert_eq!(sweeps - before, 5, "MCP {mcp:?}");
        before = sweeps;
    }
    service.close().await;
    Store::open(root.path()).expect("the lock is free");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_port_in_use_is_reported_and_the_running_configuration_stays() {
    let root = tempfile::tempdir().unwrap();
    let mut service = started(root.path(), None).await;
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let refused = service.apply(local(root.path(), Some(port))).await;
    let status = PortStatus::InUse { fagent: None };
    assert_eq!(refused, Err(ApplyError::Port { port, status }));
    assert_eq!(service.status().listener, None);
    assert!(service.source().unwrap().projects().await.is_ok());
    drop(held);

    let other_root = tempfile::tempdir().unwrap();
    let other = started(other_root.path(), Some(port)).await;
    let message = test_port(port, None).await;
    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(
        message,
        format!("Port {port} is in use by FAgent {version}")
    );
    assert_eq!(test_port(port, Some(port)).await, "In use by this app");
    drop(other);
}

/// The locked root → "Connect to it" → External, and the lock is not touched on the way.
#[tokio::test(flavor = "multi_thread")]
async fn a_locked_root_offers_the_server_that_holds_it() {
    let root = tempfile::tempdir().unwrap();
    let mut owner = started(root.path(), Some(0)).await;
    let mcp = Mcp::connect(&owner).await;
    let project = mcp.project("owned").await;
    let origin = owner.status().listener.unwrap();
    let port: u16 = origin.rsplit(':').next().unwrap().parse().unwrap();

    let mut app = service().with_known_ports(vec![port]);
    let locked = app.apply(local(root.path(), None)).await;
    let expected = ApplyError::Locked {
        root: root.path().to_path_buf(),
        servers: vec![port],
    };
    assert_eq!(locked, Err(expected));
    assert!(!app.is_running());

    let external = Target::External {
        url: origin.clone(),
        password: None,
    };
    assert_eq!(app.apply(external.clone()).await, Ok(Applied::Switched));
    assert_eq!(app.apply(external).await, Ok(Applied::Unchanged));
    let status = app.status();
    assert_eq!(status.mode, format!("External 127.0.0.1:{port}"));
    assert_eq!((status.database, status.listener), (None, None));
    assert!(app.storage().is_none(), "External opens no storage");
    let source = app.source().unwrap();
    assert_eq!(source.projects().await.unwrap()[0].project_id, project);
    let mut changes = source.follow(&project, 2);
    assert_eq!(next(&mut changes).await, Change::Connected);
    let edited = mcp.edit(&project, "#123456").await;
    let mut seen = next(&mut changes).await;
    while seen != Change::Revision(edited) {
        seen = next(&mut changes).await;
    }

    // While the owner runs, the app cannot take the root back; once it stopped, it can.
    let error = app.apply(local(root.path(), None)).await.unwrap_err();
    assert!(matches!(error, ApplyError::Locked { .. }));
    assert_eq!(app.status().mode, format!("External 127.0.0.1:{port}"));
    owner.close().await;
    let applied = app.apply(local(root.path(), None)).await;
    assert_eq!(applied, Ok(Applied::Switched));
    // The root is this app's now: another backend (`fagent-server`) is refused.
    let refused = Store::open(root.path()).err().unwrap();
    assert_eq!(refused.code, "DATA_ROOT_LOCKED");
    app.close().await;
    assert!(Store::open(root.path()).is_ok(), "close releases the lock");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_switch_keeps_the_open_database() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first");
    let mut service = started(&first, None).await;
    let file = dir.path().join("not-a-directory");
    std::fs::write(&file, "x").unwrap();
    let error = service.apply(local(&file, None)).await.unwrap_err();
    assert!(matches!(error, ApplyError::Database(_)), "{error:?}");
    let nobody = Target::External {
        url: format!("http://127.0.0.1:{}", free_port()),
        password: None,
    };
    let error = service.apply(nobody).await.unwrap_err();
    assert!(matches!(error, ApplyError::External(_)), "{error:?}");
    assert!(service.source().unwrap().projects().await.is_ok());

    let second = dir.path().join("second");
    let applied = service.apply(local(&second, None)).await;
    assert_eq!(applied, Ok(Applied::Switched));
    assert!(Store::open(&first).is_ok(), "the first root was released");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_database_test_reads_without_creating_anything() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing");
    let Target::Local { database, .. } = local(&missing, None) else {
        unreachable!()
    };
    let report = test_database(&database, None).await;
    assert_eq!(report, DatabaseReport::Sqlite(SqliteProbe::Missing));
    assert!(!missing.exists());

    let service = started(&missing, None).await;
    let open = service
        .storage()
        .map(|(options, storage)| (options.clone(), storage.clone()));
    let report = test_database(&database, open).await;
    let expected = SqliteProbe::InUseByThisApp { projects: 0 };
    assert_eq!(report, DatabaseReport::Sqlite(expected));
    let report = test_database(&database, None).await;
    assert_eq!(report, DatabaseReport::Sqlite(SqliteProbe::Locked));
}

/// The port is handed over, not closed and opened again: nothing can take it in between.
#[tokio::test(flavor = "multi_thread")]
async fn another_database_keeps_the_mcp_port() {
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let mut service = started(&dir.path().join("first"), Some(port)).await;
    Mcp::connect(&service).await.project("theirs").await;
    let stop = Arc::new(AtomicBool::new(false));
    let thief = std::thread::spawn({
        let stop = stop.clone();
        move || loop {
            if let Ok(taken) = std::net::TcpListener::bind(("127.0.0.1", port)) {
                return Some(taken);
            }
            if stop.load(Ordering::Relaxed) {
                return None;
            }
        }
    });
    let second = dir.path().join("second");
    let applied = service.apply(local(&second, Some(port))).await;
    stop.store(true, Ordering::Relaxed);
    assert!(thief.join().unwrap().is_none(), "the port was free");
    assert_eq!(applied, Ok(Applied::Switched));
    let origin = format!("http://127.0.0.1:{port}");
    assert_eq!(service.status().listener, Some(origin));
    // The listener serves the new database.
    let mcp = Mcp::connect(&service).await;
    mcp.project("ours").await;
    let projects = service.source().unwrap().projects().await.unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].slug, "ours");
    // And the port closes with it.
    service.close().await;
    assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_apps_own_server_is_no_external_one() {
    let root = tempfile::tempdir().unwrap();
    let port = free_port();
    let mut service = started(root.path(), Some(port)).await;
    let before = service.status();
    for host in ["127.0.0.1", "localhost", "[::1]", "[::ffff:127.0.0.1]"] {
        let own = Target::External {
            url: format!("http://{host}:{port}"),
            password: None,
        };
        let error = service.apply(own).await.unwrap_err();
        assert!(
            matches!(error, ApplyError::External(_)),
            "{host}: {error:?}"
        );
        assert_eq!(service.status(), before, "{host}");
        assert!(service.source().unwrap().projects().await.is_ok());
    }
    // The same port of this machine once MCP is off is anybody's.
    service.apply(local(root.path(), None)).await.unwrap();
    let other = tempfile::tempdir().unwrap();
    let _other = started(other.path(), Some(port)).await;
    let theirs = Target::External {
        url: format!("http://localhost:{port}"),
        password: None,
    };
    assert_eq!(service.apply(theirs).await, Ok(Applied::Switched));
}

/// The user moves the data folder in Finder, and then says where it is now.
#[tokio::test(flavor = "multi_thread")]
async fn a_data_folder_that_was_moved_opens_at_its_new_place() {
    let dir = tempfile::tempdir().unwrap();
    let (before, after) = (dir.path().join("before"), dir.path().join("after"));
    let port = free_port();
    let mut service = started(&before, Some(port)).await;
    let mcp = Mcp::connect(&service).await;
    let project = mcp.project("moved").await;
    std::fs::rename(&before, &after).unwrap();
    let applied = service.apply(local(&after, Some(port))).await;
    assert_eq!(applied, Ok(Applied::Switched));
    let projects = service.source().unwrap().projects().await.unwrap();
    assert_eq!(projects[0].project_id, project);
    assert!(!before.exists(), "nothing is made at the old place");

    // Another folder that somebody else holds is no reason to close this one.
    let other = tempfile::tempdir().unwrap();
    let _held = Store::open(other.path()).unwrap();
    std::fs::rename(&after, &before).unwrap();
    let error = service.apply(local(other.path(), None)).await.unwrap_err();
    assert!(matches!(error, ApplyError::Locked { .. }), "{error:?}");
    std::fs::rename(&before, &after).unwrap();
    assert!(service.source().unwrap().projects().await.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_database_that_does_not_open_is_told_in_words_of_this_app() {
    use fagent_desktop::settings::{Draft, Engine, Settings};
    let dir = tempfile::tempdir().unwrap();
    let mut settings = Settings {
        engine: Engine::Postgresql,
        data_root: Some(dir.path().into()),
        ..Settings::default()
    };
    settings.postgres.url = format!("postgresql://design@127.0.0.1:{}/fagent", free_port());
    let secrets = fagent_desktop::secrets::MemorySecrets::default();
    let target = Draft::new(settings).target(&secrets).unwrap();
    let error = service().apply(target).await.unwrap_err();
    let ApplyError::Database(message) = error else {
        panic!("{error:?}")
    };
    assert!(message.starts_with("PostgreSQL"), "{message}");
    assert!(!message.contains("DATABASE_URL"), "{message}");
}

/// The clock stands still until the server has the connection, and then goes only as fast as
/// somebody waits for it.
#[tokio::test]
async fn a_server_that_takes_the_connection_has_15_seconds_to_answer() {
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", silent.local_addr().unwrap());
    let connecting = tokio::spawn(async move {
        let password = None;
        service().apply(Target::External { url, password }).await
    });
    let (_connection, _) = silent.accept().await.unwrap();
    // The app's side has it as well.
    tokio::time::sleep(Duration::from_millis(100)).await;
    tokio::time::pause();
    let started = tokio::time::Instant::now();
    let Err(ApplyError::External(error)) = connecting.await.unwrap() else {
        panic!("nobody answered")
    };
    assert_eq!(error.message, "The server did not answer in time");
    let took = started.elapsed();
    assert!(took < Duration::from_secs(16), "{took:?}");
}

#[test]
fn the_tray_says_that_nothing_runs() {
    // Also before anything was tried, as when the keychain refuses the first start.
    assert_eq!(Status::default().line(), "Not connected");
    assert_eq!(service().status().line(), "Not connected");
}
