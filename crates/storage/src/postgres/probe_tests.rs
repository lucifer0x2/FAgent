use super::*;
use std::{
    io::{Read, Write},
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

#[test]
fn a_stalled_blocking_task_does_not_hold_the_probe_past_its_bound() {
    // The shape of a stalled DNS lookup: `lookup_host` runs `getaddrinfo` on a blocking thread.
    let started = Instant::now();
    let error = bounded(Duration::from_millis(200), async {
        tokio::task::spawn_blocking(|| std::thread::sleep(Duration::from_secs(5)))
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    })
    .unwrap_err();
    assert_eq!(error.code, "STORAGE_UNAVAILABLE");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
}

/// Reads the first message of one connection, answers with `answer`, and reads on until the
/// client is gone.
fn server(answer: Vec<u8>) -> (u16, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut connection, _) = listener.accept().unwrap();
        let mut buffer = [0; 1024];
        let _ = connection.read(&mut buffer).unwrap();
        connection.write_all(&answer).unwrap();
        while connection.read(&mut buffer).is_ok_and(|read| read > 0) {}
    });
    (port, server)
}

fn message(kind: u8, body: &[u8]) -> Vec<u8> {
    let length = (body.len() as u32 + 4).to_be_bytes();
    [&[kind], &length[..], body].concat()
}

/// The refusal of a server, whose own text names what it was asked for.
fn refusal(state: &str) -> Vec<u8> {
    let fields = format!("SFATAL\0C{state}\0Mno entry for SECRET_USER in SECRET_DB\0\0");
    message(b'E', fields.as_bytes())
}

fn refused(answer: Vec<u8>, more: &str) -> String {
    let (port, server) = server(answer);
    let config = PostgresConfig::new(format!(
        "host=127.0.0.1 port={port} user=SECRET_USER dbname=SECRET_DB {more}"
    ));
    let error = probe_postgres(&config).unwrap_err();
    server.join().unwrap();
    assert_eq!(
        (error.code.as_str(), error.retryable),
        ("STORAGE_FAILED", false)
    );
    for secret in ["SECRET", "DO_NOT_ECHO", "127.0.0.1", &port.to_string()] {
        assert!(!error.to_string().contains(secret), "{error}");
    }
    error.message
}

#[test]
fn a_refused_login_names_what_to_correct() {
    let password = "password=DO_NOT_ECHO";
    let cleartext = message(b'R', &3_u32.to_be_bytes());
    for (answer, more, told) in [
        (refusal("28P01"), password, "user or password"),
        (refusal("28000"), password, "does not let this user in"),
        (refusal("3D000"), password, "database does not exist"),
        (
            refusal("42501"),
            password,
            "may not connect to this database",
        ),
        (cleartext.clone(), "", "without a password"),
        (b"N".to_vec(), "password=DO_NOT_ECHO sslmode=require", "TLS"),
        (b"S".to_vec(), "sslmode=require", "TLS"),
        (
            cleartext,
            "password=DO_NOT_ECHO channel_binding=require",
            "TLS",
        ),
        // Nothing is known about any other failure.
        (
            refusal("XX000"),
            password,
            "Project database operation failed",
        ),
        (
            message(b'R', &7_u32.to_be_bytes()),
            password,
            "Project database operation failed",
        ),
    ] {
        let text = refused(answer, more);
        assert!(text.contains(told), "{told}: {text}");
    }
}
