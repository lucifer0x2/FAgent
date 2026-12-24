//! What runs behind the viewer: in Local mode one `Storage`, the `AppState` over it and an
//! optional loopback listener (API and MCP); in External mode a connection to another server.
//!
//! [`Service::apply`] moves from one configuration to the next. It builds the new part before
//! it drops the old one, so a failure leaves the previous configuration running.
use crate::settings::DEFAULT_PORT;
use crate::source::parse_origin;
use crate::source::{LocalSource, RemoteInfo, RemoteSource, Source, SourceError};
use fagent_server::{
    embed::{
        port_probe, probe_postgres, probe_sqlite, FagentInfo, PortStatus, PostgresProbe,
        ServerHandle, SqliteProbe, StorageOptions,
    },
    AppState, Config, RenderBackend,
};
use fagent_storage::{DatabaseSchema, PostgresConfig, Storage, StorageError};
use std::{
    fmt,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::net::TcpListener;

mod probe;

pub use probe::{test_database, test_external, test_port, DatabaseReport};

/// How long a replaced render runner may finish the job it is running.
const JOBS_GRACE: Duration = Duration::from_secs(5);
/// How long this process's own lock on a closed data root may take to go away: a read still
/// running on a blocking thread keeps the storage until it returns.
const RELEASE_WAIT: Duration = Duration::from_secs(3);

/// A complete configuration to run, with its secrets. Deliberately not `Debug`.
#[derive(Clone, PartialEq)]
pub enum Target {
    Local {
        database: DatabaseTarget,
        /// The MCP listener's port on `127.0.0.1`; `None` opens no listener.
        mcp: Option<u16>,
    },
    External {
        /// The server's origin.
        url: String,
        password: Option<String>,
    },
}

#[derive(Clone, PartialEq)]
pub enum DatabaseTarget {
    Sqlite {
        root: PathBuf,
    },
    Postgres {
        config: PostgresTarget,
        /// Holds only the `<slug>/inbox` directories asset imports read.
        root: PathBuf,
    },
}

#[derive(Clone, PartialEq)]
pub struct PostgresTarget {
    pub url: String,
    pub schema: String,
    pub pool_size: usize,
    pub connect_timeout: Duration,
    pub statement_timeout: Duration,
    pub lock_timeout: Duration,
    pub operation_timeout: Duration,
}

impl PostgresTarget {
    fn config(&self) -> Result<PostgresConfig, StorageError> {
        let mut config = PostgresConfig::new(self.url.clone());
        config.schema = DatabaseSchema::parse(&self.schema)?;
        config.pool_size = self.pool_size;
        config.connect_timeout = self.connect_timeout;
        config.statement_timeout = self.statement_timeout;
        config.lock_timeout = self.lock_timeout;
        config.operation_timeout = self.operation_timeout;
        Ok(config)
    }
}

impl DatabaseTarget {
    fn options(&self) -> Result<StorageOptions, StorageError> {
        Ok(match self {
            Self::Sqlite { root } => StorageOptions::Sqlite {
                data_root: root.clone(),
            },
            Self::Postgres { config, root } => StorageOptions::Postgres {
                config: config.config()?,
                data_root: root.clone(),
            },
        })
    }

    /// The storage `self` opened also serves `next`. A SQLite root compares by the directory
    /// it names, because this process holds its lock under every spelling.
    fn serves(&self, next: &Self) -> bool {
        match (self, next) {
            (Self::Sqlite { root: a }, Self::Sqlite { root: b }) => {
                a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
            }
            _ => self == next,
        }
    }

    /// For the bottom bar; never credentials.
    fn label(&self) -> String {
        match self {
            Self::Sqlite { .. } => "SQLite".into(),
            Self::Postgres { config, .. } => {
                format!("PostgreSQL {}", crate::settings::postgres_host(&config.url))
            }
        }
    }
}

/// Why a configuration could not be started. Every message is safe to show.
#[derive(Debug, Clone, PartialEq)]
pub enum ApplyError {
    /// Another process owns the SQLite root. `servers` are the FAgent servers found on the
    /// configured port and the default one; any of them may be the owner.
    Locked {
        root: PathBuf,
        servers: Vec<u16>,
    },
    /// The MCP port cannot be used.
    Port {
        port: u16,
        status: PortStatus,
    },
    Database(String),
    External(SourceError),
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locked { .. } => {
                write!(f, "This data root is used by another FAgent server")
            }
            Self::Port { port, status } => match status {
                PortStatus::InUse {
                    fagent: Some(FagentInfo { version }),
                } => {
                    let version = version.as_deref().unwrap_or("(older version)");
                    write!(f, "Port {port} is in use by FAgent {version}")
                }
                PortStatus::InUse { fagent: None } => {
                    write!(f, "Port {port} is in use by another process")
                }
                PortStatus::Denied => write!(f, "The system does not allow port {port}"),
                PortStatus::Free => write!(f, "Port {port} could not be opened"),
            },
            Self::Database(message) => write!(f, "{message}"),
            Self::External(error) => write!(f, "{}", error.message),
        }
    }
}

/// What [`Service::apply`] changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    Unchanged,
    /// A new `AppState` over the same storage: tabs stay open and follow the new source from
    /// their last revision.
    Restarted,
    /// Another database or server: project IDs and revisions mean nothing across it, so every
    /// tab closes.
    Switched,
}

/// The state shown in the bottom bar and the tray.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// `Local` or `External host:port`.
    pub mode: String,
    /// The database in Local mode; never credentials.
    pub database: Option<String>,
    /// The listener's origin (`http://127.0.0.1:<port>`) while MCP is on.
    pub listener: Option<String>,
    /// External mode, when the server sends no live updates.
    pub live_updates: bool,
}

impl Status {
    /// `Local · SQLite · MCP On 127.0.0.1:3847`, for the tray.
    pub fn line(&self) -> String {
        let mut line = self.mode.clone();
        if let Some(database) = &self.database {
            line = format!("{line} · {database} · {}", self.mcp());
        }
        line
    }

    /// `MCP Off` or `MCP On 127.0.0.1:<port>`.
    pub fn mcp(&self) -> String {
        match &self.listener {
            Some(origin) => format!("MCP On {}", origin.trim_start_matches("http://")),
            None => "MCP Off".into(),
        }
    }

    pub fn mcp_url(&self) -> Option<String> {
        self.listener.as_ref().map(|origin| format!("{origin}/mcp"))
    }
}

struct Local {
    database: DatabaseTarget,
    options: StorageOptions,
    storage: Storage,
    state: AppState,
    listener: Option<ServerHandle>,
    /// As configured: port 0 (tests) binds another one.
    mcp: Option<u16>,
}

struct Remote {
    source: RemoteSource,
    info: RemoteInfo,
    url: String,
    password: Option<String>,
}

enum Active {
    None,
    Local(Box<Local>),
    Remote(Box<Remote>),
}

pub struct Service {
    /// `Config::workspace`: the desktop app ships no web viewer, so `web/dist` under it is
    /// absent and the listener serves the API and MCP only.
    workspace: PathBuf,
    /// Ports looked at besides the configured one when a data root is locked.
    known_ports: Vec<u16>,
    /// The first `Config` of this process. Building one hashes the running executable, which
    /// does not change, so later ones only take another `base_url`.
    config: Option<Config>,
    generation: Generation,
    active: Active,
}

/// Counts what `apply` replaced, also when it then reports an error.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Generation {
    /// Another database or server.
    pub connection: u64,
    /// Another `AppState` or remote session; sources of the old one end.
    pub source: u64,
}

impl Service {
    /// Nothing runs until the first [`Service::apply`].
    pub fn new(workspace: PathBuf) -> Self {
        Self {
            workspace,
            known_ports: vec![DEFAULT_PORT],
            config: None,
            generation: Generation::default(),
            active: Active::None,
        }
    }

    /// Replaces the ports looked at when a data root is locked (by default 3847), so that a
    /// test never talks to a server it did not start.
    pub fn with_known_ports(mut self, ports: Vec<u16>) -> Self {
        self.known_ports = ports;
        self
    }

    pub fn is_running(&self) -> bool {
        !matches!(self.active, Active::None)
    }

    /// The source of the running configuration. A new one is needed after every
    /// [`Applied::Restarted`] and [`Applied::Switched`].
    pub fn source(&self) -> Option<Arc<dyn Source>> {
        match &self.active {
            Active::None => None,
            Active::Local(local) => Some(Arc::new(LocalSource::new(local.state.clone()))),
            Active::Remote(remote) => Some(Arc::new(remote.source.clone())),
        }
    }

    pub fn generation(&self) -> Generation {
        self.generation
    }

    fn switched(&mut self) {
        self.generation.connection += 1;
        self.generation.source += 1;
    }

    pub fn status(&self) -> Status {
        match &self.active {
            Active::None => Status {
                mode: "Not connected".into(),
                ..Status::default()
            },
            Active::Local(local) => Status {
                mode: "Local".into(),
                database: Some(local.database.label()),
                listener: local
                    .listener
                    .as_ref()
                    .map(|listener| format!("http://{}", listener.local_addr())),
                live_updates: true,
            },
            Active::Remote(remote) => Status {
                mode: format!("External {}", host(&remote.url)),
                database: None,
                listener: None,
                live_updates: remote.info.live_updates,
            },
        }
    }

    /// The storage this process has open, for probes and memory statistics.
    pub fn storage(&self) -> Option<(&StorageOptions, &Storage)> {
        match &self.active {
            Active::Local(local) => Some((&local.options, &local.storage)),
            _ => None,
        }
    }

    pub async fn apply(&mut self, target: Target) -> Result<Applied, ApplyError> {
        match target {
            Target::External { url, password } => self.connect(url, password).await,
            Target::Local { database, mcp } => match &self.active {
                Active::Local(local) if local.database.serves(&database) => {
                    if local.mcp == mcp {
                        return Ok(Applied::Unchanged);
                    }
                    self.restart(mcp).await?;
                    Ok(Applied::Restarted)
                }
                _ => self.open(database, mcp).await,
            },
        }
    }

    async fn connect(
        &mut self,
        url: String,
        password: Option<String>,
    ) -> Result<Applied, ApplyError> {
        if let Active::Remote(remote) = &self.active {
            if remote.url == url && remote.password == password {
                return Ok(Applied::Unchanged);
            }
        }
        let (source, info) = RemoteSource::connect(&url, password.clone())
            .await
            .map_err(ApplyError::External)?;
        self.close().await;
        self.active = Active::Remote(Box::new(Remote {
            source,
            info,
            url,
            password,
        }));
        self.switched();
        Ok(Applied::Switched)
    }

    /// Opens another storage, then replaces the running configuration.
    async fn open(
        &mut self,
        database: DatabaseTarget,
        mcp: Option<u16>,
    ) -> Result<Applied, ApplyError> {
        let options = database
            .options()
            .map_err(|error| ApplyError::Database(error.message))?;
        // The replaced listener may hold the very port asked for; it closes before the bind.
        let held = match (&self.active, mcp) {
            (Active::Local(local), Some(port)) => local.mcp == Some(port),
            _ => false,
        };
        let listener = match mcp {
            Some(port) if !held => Some(bind(port).await?),
            _ => None,
        };
        let storage = self.open_storage(&options, mcp).await?;
        self.close().await;
        let listener = match (held, mcp) {
            // The port was this process's own until a moment ago. If something else took it,
            // the app still runs, without MCP, and the caller reports the port.
            (true, Some(port)) => bind(port).await.map(Some),
            _ => Ok(listener),
        };
        let (listener, failed) = match listener {
            Ok(listener) => (listener, None),
            Err(error) => (None, Some(error)),
        };
        let mcp = listener.as_ref().and(mcp);
        let (state, listener) = self.serve(storage.clone(), listener).await;
        self.active = Active::Local(Box::new(Local {
            database,
            options,
            storage,
            state,
            listener,
            mcp,
        }));
        self.switched();
        match failed {
            None => Ok(Applied::Switched),
            Some(error) => Err(error),
        }
    }

    async fn open_storage(
        &self,
        options: &StorageOptions,
        mcp: Option<u16>,
    ) -> Result<Storage, ApplyError> {
        let opening = options.clone();
        let opened = tokio::task::spawn_blocking(move || opening.open())
            .await
            .map_err(|_| ApplyError::Database("The database could not be opened".into()))?;
        let error = match opened {
            Ok(storage) => return Ok(storage),
            Err(error) => error,
        };
        match error.downcast_ref::<StorageError>() {
            Some(StorageError { code, .. }) if code == "DATA_ROOT_LOCKED" => {
                Err(ApplyError::Locked {
                    root: options.data_root().to_path_buf(),
                    servers: probe::fagent_ports(mcp, &self.known_ports).await,
                })
            }
            Some(error) => Err(ApplyError::Database(error.message.clone())),
            None => Err(ApplyError::Database(error.to_string())),
        }
    }

    /// Replaces the `AppState` over the same `Storage` clone: no reopen, node memory kept.
    async fn restart(&mut self, mcp: Option<u16>) -> Result<(), ApplyError> {
        let listener = match mcp {
            Some(port) => Some(bind(port).await?),
            None => None,
        };
        let Active::Local(mut local) = std::mem::replace(&mut self.active, Active::None) else {
            unreachable!("only a local configuration restarts");
        };
        retire(local.listener.take(), &local.state).await;
        let (state, listener) = self.serve(local.storage.clone(), listener).await;
        local.state = state;
        local.listener = listener;
        local.mcp = mcp;
        self.active = Active::Local(local);
        self.generation.source += 1;
        Ok(())
    }

    /// A new `AppState` over `storage`, serving `listener` when there is one.
    async fn serve(
        &mut self,
        storage: Storage,
        listener: Option<TcpListener>,
    ) -> (AppState, Option<ServerHandle>) {
        let port = listener
            .as_ref()
            .and_then(|listener| listener.local_addr().ok())
            .map_or(0, |address| address.port());
        let mut config = match self.config.take() {
            Some(config) => config,
            None => {
                let workspace = self.workspace.clone();
                tokio::task::spawn_blocking(move || {
                    Config::for_backend(workspace, port, RenderBackend::Vello)
                })
                .await
                .expect("the running executable is readable")
            }
        };
        config.base_url = format!("http://127.0.0.1:{port}");
        self.config = Some(config.clone());
        let state = AppState::new(storage, config);
        let handle = listener.map(|listener| ServerHandle::serve(listener, state.clone()));
        (state, handle)
    }

    /// Stops the listener and releases the storage (the SQLite lock included).
    pub async fn close(&mut self) {
        let Active::Local(mut local) = std::mem::replace(&mut self.active, Active::None) else {
            return;
        };
        retire(local.listener.take(), &local.state).await;
        let root = match &local.database {
            DatabaseTarget::Sqlite { root } => Some(root.clone()),
            DatabaseTarget::Postgres { .. } => None,
        };
        // Dropping PostgreSQL's pool blocks, which a runtime thread must not.
        let _ = tokio::task::spawn_blocking(move || drop(local)).await;
        if let Some(root) = root {
            released(&root).await;
        }
    }
}

/// Ends an `AppState`: its listener (with the grace period for open requests), its event
/// streams and its render runner.
async fn retire(listener: Option<ServerHandle>, state: &AppState) {
    state.begin_shutdown();
    if let Some(listener) = listener {
        if let Err(error) = listener.stop().await {
            eprintln!("listener: {error}");
        }
    }
    state.stop_jobs(JOBS_GRACE).await;
}

/// Waits until this process's own lock on `root` is gone, within [`RELEASE_WAIT`]. It is not
/// a retry on somebody else's lock: that one is reported at the next open.
async fn released(root: &Path) {
    let deadline = Instant::now() + RELEASE_WAIT;
    while Instant::now() < deadline {
        match probe_sqlite(root, None) {
            Ok(SqliteProbe::Locked) => tokio::time::sleep(Duration::from_millis(25)).await,
            _ => return,
        }
    }
}

async fn bind(port: u16) -> Result<TcpListener, ApplyError> {
    // A bind on 127.0.0.1 can succeed beside a listener on 0.0.0.0, so probe first.
    let status = port_probe(port).await;
    if status != PortStatus::Free {
        return Err(ApplyError::Port { port, status });
    }
    TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
        .await
        .map_err(|_| ApplyError::Port {
            port,
            status: PortStatus::Free,
        })
}

fn host(url: &str) -> String {
    match parse_origin(url) {
        Ok(url) => match (url.host_str(), url.port()) {
            (Some(host), Some(port)) => format!("{host}:{port}"),
            (Some(host), None) => host.into(),
            _ => url.to_string(),
        },
        Err(_) => "?".into(),
    }
}
