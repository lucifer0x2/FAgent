//! What a settings screen is told when a real server refuses the connection.
mod postgres_support;
use fagent_storage::*;
use postgres::config::Host;
use postgres_support::url;

#[test]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
fn the_probe_names_what_the_server_refused() {
    let right: postgres::Config = url().parse().unwrap();
    let [Host::Tcp(host)] = right.get_hosts() else {
        panic!("one TCP host expected");
    };
    let password = std::str::from_utf8(right.get_password().unwrap()).unwrap();
    let probe = |user: &str, password: &str, database: &str, more: &str| {
        let port = right.get_ports()[0];
        let password = match password {
            "" => String::new(),
            password => format!("password='{password}'"),
        };
        probe_postgres(&PostgresConfig::new(format!(
            "host={host} port={port} user={user} dbname={database} {password} {more}"
        )))
    };
    let (user, database) = (right.get_user().unwrap(), right.get_dbname().unwrap());
    probe(user, password, database, "").unwrap();
    for (result, told) in [
        (probe(user, "SECRET", database, ""), "user or password"),
        (probe("nobody", password, database, ""), "user or password"),
        (probe(user, "", database, ""), "without a password"),
        (
            probe(user, password, "nowhere", ""),
            "database does not exist",
        ),
        (probe(user, password, database, "sslmode=require"), "TLS"),
    ] {
        let error = result.unwrap_err();
        assert_eq!(error.code, "STORAGE_FAILED");
        assert!(error.message.contains(told), "{told}: {error}");
        for secret in ["SECRET", password, "nobody", "nowhere"] {
            assert!(!error.to_string().contains(secret), "{error}");
        }
    }
}
