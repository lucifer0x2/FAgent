use super::*;
use std::{
    io::Read,
    net::TcpListener,
    time::{Duration, Instant},
};

#[test]
fn a_server_that_accepts_but_never_answers_is_dropped_at_the_deadline() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    // Reads the startup message, never answers, and reports whether the client then closed.
    let server = std::thread::spawn(move || {
        let (mut connection, _) = listener.accept().unwrap();
        connection
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut buffer = [0; 1024];
        loop {
            match connection.read(&mut buffer) {
                Ok(0) => return true,
                Ok(_) => continue,
                Err(_) => return false,
            }
        }
    });
    let mut config = PostgresConfig::new(format!(
        "host=127.0.0.1 port={port} user=test password=DO_NOT_ECHO dbname=test sslmode=disable"
    ));
    config.operation_timeout = Duration::from_millis(300);
    let started = Instant::now();
    let error = probe_postgres(&config).unwrap_err();
    assert_eq!(error.code, "STORAGE_UNAVAILABLE");
    assert!(!error.to_string().contains("DO_NOT_ECHO"));
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    assert!(server.join().unwrap(), "the probe kept its connection open");
}
