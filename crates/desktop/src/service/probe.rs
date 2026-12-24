//! The settings screen's read-only checks. None of them creates a data root, a lock file, a
//! schema or a project, and none signals the process that holds a port.
use super::*;

/// The result of "Test connection" for a database, as shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DatabaseReport {
    Sqlite(SqliteProbe),
    Postgres(PostgresProbe),
    Failed(String),
}

impl fmt::Display for DatabaseReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let projects = |count: u64| match count {
            1 => "1 project".to_owned(),
            count => format!("{count} projects"),
        };
        match self {
            Self::Sqlite(SqliteProbe::Missing) => {
                write!(f, "The folder does not exist; Apply creates it")
            }
            Self::Sqlite(SqliteProbe::Available { projects: count }) => {
                write!(f, "Available, {}", projects(*count as u64))
            }
            Self::Sqlite(SqliteProbe::Locked) => write!(f, "Used by another FAgent server"),
            Self::Sqlite(SqliteProbe::InUseByThisApp { projects: count }) => {
                write!(f, "Open in this app, {}", projects(*count as u64))
            }
            Self::Postgres(PostgresProbe::Ready {
                server_version,
                projects: count,
            }) => write!(
                f,
                "Ready, PostgreSQL {server_version}, {}",
                projects(*count)
            ),
            Self::Postgres(PostgresProbe::Uninitialized { server_version, .. }) => write!(
                f,
                "PostgreSQL {server_version}, not initialized; Apply creates the FAgent schema"
            ),
            Self::Failed(message) => write!(f, "{message}"),
        }
    }
}

/// `open` is the storage this app has open ([`Service::storage`]).
pub async fn test_database(
    database: &DatabaseTarget,
    open: Option<(StorageOptions, Storage)>,
) -> DatabaseReport {
    let options = match database.options() {
        Ok(options) => options,
        Err(error) => return DatabaseReport::Failed(error.message),
    };
    let probed = tokio::task::spawn_blocking(move || match &options {
        StorageOptions::Sqlite { data_root } => {
            let open = open.as_ref().map(|(options, storage)| (options, storage));
            probe_sqlite(data_root, open).map(DatabaseReport::Sqlite)
        }
        StorageOptions::Postgres { config, .. } => {
            probe_postgres(config).map(DatabaseReport::Postgres)
        }
    })
    .await;
    match probed {
        Ok(Ok(report)) => report,
        Ok(Err(error)) => DatabaseReport::Failed(error.message),
        Err(_) => DatabaseReport::Failed("The check failed".into()),
    }
}

/// `own` is the port of this app's running listener.
pub async fn test_port(port: u16, own: Option<u16>) -> String {
    if own == Some(port) {
        return "In use by this app".into();
    }
    match port_probe(port).await {
        PortStatus::Free => "Free".into(),
        status => ApplyError::Port { port, status }.to_string(),
    }
}

pub async fn test_external(url: &str, password: Option<String>) -> Result<RemoteInfo, SourceError> {
    RemoteSource::connect(url, password)
        .await
        .map(|(_, info)| info)
}

/// The FAgent servers answering on the configured MCP port and on the `known` ones.
pub(super) async fn fagent_ports(mcp: Option<u16>, known: &[u16]) -> Vec<u16> {
    let known = known.iter().copied().filter(|port| mcp != Some(*port));
    let mut found = Vec::new();
    for port in mcp.into_iter().chain(known) {
        if let PortStatus::InUse { fagent: Some(_) } = port_probe(port).await {
            found.push(port);
        }
    }
    found
}
