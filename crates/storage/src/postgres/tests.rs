use super::*;
use std::{net::TcpListener, time::Instant};

#[test]
fn invalid_database_configuration_is_client_safe() {
    let config = PostgresConfig::new("host=secret.invalid password=DO_NOT_ECHO unknown=1");
    let error = match PostgresBackend::with_config(config) {
        Ok(_) => panic!("invalid driver option accepted"),
        Err(error) => error,
    };
    assert_eq!(error.code, "VALIDATION_FAILED");
    assert!(!error.to_string().contains("DO_NOT_ECHO"));
    let mut config = PostgresConfig::new("host=127.0.0.1");
    config.pool_size = 0;
    assert!(config.driver().is_err());
}

#[test]
fn a_redacted_url_is_the_same_connection_without_a_password() {
    let is_redacted = |url: &str, redacted: &str| is_redacted_postgres_url(url, redacted).unwrap();
    let url = "postgres://user:DO_NOT_ECHO@db.example:5433/design?sslmode=require";
    let redacted = "postgres://user@db.example:5433/design?sslmode=require";
    assert!(is_redacted(url, redacted));
    assert!(is_redacted(redacted, redacted));
    for other in [
        url,
        "postgres://user@db.example/design?sslmode=require",
        "postgres://other@db.example:5433/design?sslmode=require",
        "postgres://user@db.example:5433/design",
        "postgres://user@db.example:none/design",
    ] {
        assert!(!is_redacted(url, other), "{other}");
    }
    // The driver finds a password where the URL syntax ends the host.
    let raw = "postgres://user:1#DO_NOT_ECHO@db.example/design";
    assert!(!is_redacted(raw, raw));
    let error = is_redacted_postgres_url("postgres://DO_NOT_ECHO@db?x=1", redacted).unwrap_err();
    assert!(!error.to_string().contains("DO_NOT_ECHO"));
}

#[test]
fn unresponsive_handshake_has_a_finite_operation_wait() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (connection, _) = listener.accept().unwrap();
        std::thread::sleep(Duration::from_millis(350));
        drop(connection);
    });
    let mut config = PostgresConfig::new(format!(
        "host=127.0.0.1 port={} user=test dbname=test sslmode=disable",
        address.port()
    ));
    config.pool_size = 1;
    config.operation_timeout = Duration::from_millis(100);
    config.connect_timeout = Duration::from_millis(100);
    let start = Instant::now();
    let error = match PostgresBackend::with_config(config) {
        Ok(_) => panic!("unresponsive server connected"),
        Err(error) => error,
    };
    assert_eq!(error.code, "STORAGE_UNAVAILABLE");
    assert!(start.elapsed() < Duration::from_secs(1));
    server.join().unwrap();
}

#[test]
fn refused_connection_is_retryable_and_client_safe() {
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut config = PostgresConfig::new(format!(
        "host=127.0.0.1 port={port} user=SECRET_USER password=DO_NOT_ECHO dbname=SECRET_DB sslmode=disable"
    ));
    config.pool_size = 1;
    config.connect_timeout = Duration::from_millis(500);
    config.operation_timeout = Duration::from_secs(5);
    let start = Instant::now();
    let error = match PostgresBackend::with_config(config) {
        Ok(_) => panic!("closed port connected"),
        Err(error) => error,
    };
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(error.code, "STORAGE_UNAVAILABLE");
    assert!(error.retryable);
    let text = format!(
        "{error} {error:?} {}",
        serde_json::to_string(&error).unwrap()
    );
    for secret in [
        "SECRET_USER",
        "DO_NOT_ECHO",
        "SECRET_DB",
        "127.0.0.1",
        &port.to_string(),
    ] {
        assert!(!text.contains(secret), "error echoes {secret}");
    }
}

#[test]
fn sessions_put_the_configured_schema_first_on_the_search_path() {
    let options =
        |config: &PostgresConfig| config.driver().unwrap().get_options().map(str::to_owned);
    let mut config = PostgresConfig::new("host=127.0.0.1 user=test dbname=test");
    assert_eq!(config.schema, DatabaseSchema::default());
    let default = options(&config).unwrap();
    assert!(
        default.starts_with("-c search_path=\"fagent_runtime_v1\",pg_catalog "),
        "{default}"
    );
    config.schema = DatabaseSchema::parse("public").unwrap();
    let public = options(&config).unwrap();
    assert!(
        public.starts_with("-c search_path=\"public\",pg_catalog "),
        "{public}"
    );
}

#[test]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
fn postgres_projects_leave_an_hour_after_their_last_view() {
    use crate::memory::{residency_tests, Memory};
    let url = std::env::var("TASK19_POSTGRES_URL").expect("run scripts/task19-check.sh");
    let clock = Arc::new(fagent_node_memory::ManualClock::default());
    let mut backend = PostgresBackend::with_config(PostgresConfig::new(url)).unwrap();
    backend.memory = Memory::new(clock.clone());
    let storage = crate::Storage::new(backend);
    residency_tests::a_project_leaves_an_hour_after_its_last_view(storage, &clock);
}
