//! What runs behind the viewer: in Local mode one `Storage`, the `AppState` over it and an
//! optional loopback listener (API and MCP); in External mode a connection to another server.
//!
//! A change has two steps. [`Service::prepare`] does everything that can fail (open the
//! database, take the port, reach the server) beside what runs; [`Service::install`] then puts
//! it in place and cannot fail. The caller saves the settings in between, so an error at any
//! point leaves the previous configuration running and saved.
use crate::selected::Selected;
use crate::settings::DEFAULT_PORT;
use crate::source::{
    is_same_listener, parse_origin, Findings, LocalSource, Reads, RemoteInfo, RemoteSource, Source,
    SourceError,
};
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
    net::TcpListener,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

mod port;
mod probe;

use port::Port;
pub use probe::{test_database, test_external, test_port, DatabaseReport};

/// How long a replaced render runner may finish the job it is running.
const JOBS_GRACE: Duration = Duration::from_secs(5);
/// How long this process's own lock on a closed data root may take to go away: a read still
/// running on a blocking thread keeps the storage until it returns.
const RELEASE_WAIT: Duration = Duration::from_secs(3);

const NOT_CONNECTED: &str = "Not connected";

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

    /// The storage `self` opened also serves `next`. A root compares by the directory it names:
    /// this process holds the lock of a SQLite one under every spelling.
    fn serves(&self, next: &Self) -> bool {
        let same = |a: &Path, b: &Path| {
            a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
        };
        match (self, next) {
            (Self::Sqlite { root: a }, Self::Sqlite { root: b }) => same(a, b),
            (
                Self::Postgres { config, root },
                Self::Postgres {
                    config: next_config,
                    root: next_root,
                },
            ) => config == next_config && same(root, next_root),
            _ => false,
        }
    }

    fn root(&self) -> &Path {
        match self {
            Self::Sqlite { root } | Self::Postgres { root, .. } => root,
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
    /// The configuration works but could not be saved, so it does not run either.
    NotSaved(String),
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
            Self::Database(message) | Self::NotSaved(message) => write!(f, "{message}"),
            Self::External(error) => write!(f, "{}", error.message),
        }
    }
}

/// What an applied configuration changed.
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
    /// External mode: the server is a public viewer, which has no MCP server.
    pub is_read_only: bool,
}

impl Status {
    pub fn is_running(&self) -> bool {
        !self.mode.is_empty() && self.mode != NOT_CONNECTED
    }

    /// `Local · SQLite · MCP On 127.0.0.1:3847`, for the tray.
    pub fn line(&self) -> String {
        if !self.is_running() {
            return NOT_CONNECTED.into();
        }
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
    /// The folder of a SQLite database, wherever it is by now.
    folder: Option<Folder>,
    options: StorageOptions,
    storage: Storage,
    /// Of every source over `storage`.
    reads: Reads,
    findings: Findings,
    state: AppState,
    listener: Option<ServerHandle>,
    /// The socket `listener` serves. The next configuration can serve it too, so a port that
    /// stays the same is never closed.
    socket: Option<TcpListener>,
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
    validate_on_load: bool,
    /// What the window says is selected; every `AppState` tells it to agents.
    selected: Selected,
    active: Active,
}

/// A configuration that is ready to run. Nothing that runs was touched for it.
pub struct Prepared(Change);

enum Change {
    None,
    /// The same storage, with another listener or none.
    Restart {
        port: Option<Port>,
        mcp: Option<u16>,
    },
    Open(Box<Opened>),
    Connect(Box<Remote>),
}

struct Opened {
    database: DatabaseTarget,
    options: StorageOptions,
    storage: Storage,
    port: Option<Port>,
    mcp: Option<u16>,
}

impl Prepared {
    /// What [`Service::install`] will change.
    pub fn applied(&self) -> Applied {
        match self.0 {
            Change::None => Applied::Unchanged,
            Change::Restart { .. } => Applied::Restarted,
            Change::Open(_) | Change::Connect(_) => Applied::Switched,
        }
    }

    /// Lets go of it without running it.
    pub async fn discard(self) {
        // Dropping PostgreSQL's pool blocks, which a runtime thread must not.
        let _ = tokio::task::spawn_blocking(move || drop(self)).await;
    }
}

impl Service {
    /// Nothing runs until the first [`Service::apply`].
    pub fn new(workspace: PathBuf) -> Self {
        Self {
            workspace,
            known_ports: vec![DEFAULT_PORT],
            config: None,
            validate_on_load: false,
            selected: Selected::default(),
            active: Active::None,
        }
    }

    /// Whether a project is validated in full once it is loaded, for what the next
    /// [`Service::install`] leaves running: also a storage that stays open.
    pub fn set_validate_on_load(&mut self, on: bool) {
        self.validate_on_load = on;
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

    /// Where the window writes down what is selected.
    pub fn selected(&self) -> &Selected {
        &self.selected
    }

    /// The source of the running configuration. A new one is needed after every
    /// [`Applied::Restarted`] and [`Applied::Switched`].
    pub fn source(&self) -> Option<Arc<dyn Source>> {
        match &self.active {
            Active::None => None,
            Active::Local(local) => {
                let (reads, findings) = (local.reads.clone(), local.findings.clone());
                let source = LocalSource::new(local.state.clone(), reads, findings);
                Some(Arc::new(source))
            }
            Active::Remote(remote) => Some(Arc::new(remote.source.clone())),
        }
    }

    pub fn status(&self) -> Status {
        match &self.active {
            Active::None => Status {
                mode: NOT_CONNECTED.into(),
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
                is_read_only: false,
            },
            Active::Remote(remote) => Status {
                mode: format!("External {}", host(&remote.url)),
                database: None,
                listener: None,
                live_updates: remote.info.live_updates,
                is_read_only: remote.info.read_only,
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

    /// The origin is this app's own listener, which External mode closes.
    pub fn is_own(&self, origin: &str) -> bool {
        let Active::Local(local) = &self.active else {
            return false;
        };
        local.listener.as_ref().is_some_and(|listener| {
            parse_origin(origin).is_ok_and(|url| is_same_listener(&url, listener.local_addr()))
        })
    }

    /// [`Service::prepare`] and [`Service::install`] in one step.
    pub async fn apply(&mut self, target: Target) -> Result<Applied, ApplyError> {
        let prepared = self.prepare(target).await?;
        Ok(self.install(prepared).await)
    }

    /// The user has moved the folder of the running database to where `target` is. The database
    /// cannot read there any more, but still has it locked.
    pub fn has_moved_to(&self, target: &Target) -> bool {
        let Target::Local { database, .. } = target else {
            return false;
        };
        match (&self.active, database) {
            (Active::Local(local), DatabaseTarget::Sqlite { root }) => {
                let same = local.folder.is_some() && local.folder == folder(root);
                same && !local.database.serves(database)
            }
            _ => false,
        }
    }

    /// Gets `target` ready to run beside what runs now. Only a database whose folder
    /// [has moved](Self::has_moved_to) there is closed for it; a caller drops its sources first.
    pub async fn prepare(&mut self, target: Target) -> Result<Prepared, ApplyError> {
        let moved = self.has_moved_to(&target);
        let change = match target {
            Target::External { url, password } => self.connect(url, password).await?,
            Target::Local { database, mcp } => {
                if moved {
                    self.close().await;
                    released(database.root()).await;
                }
                self.configure().await?;
                match &self.active {
                    Active::Local(local) if local.database.serves(&database) => {
                        if local.mcp == mcp {
                            Change::None
                        } else {
                            let port = self.port(mcp).await?;
                            Change::Restart { port, mcp }
                        }
                    }
                    _ => self.open(database, mcp).await?,
                }
            }
        };
        Ok(Prepared(change))
    }

    /// Replaces what runs. A caller that switches first drops the sources it has: they keep
    /// the old storage open, which this waits for.
    pub async fn install(&mut self, prepared: Prepared) -> Applied {
        let applied = prepared.applied();
        match prepared.0 {
            Change::None => {}
            Change::Restart { port, mcp } => self.restart(port, mcp).await,
            Change::Open(opened) => {
                self.close().await;
                let Opened {
                    database,
                    options,
                    storage,
                    port,
                    mcp,
                } = *opened;
                let findings = Findings::of(&storage);
                // An agent may load a project as soon as the port answers.
                storage.set_validate_on_load(self.validate_on_load);
                let selected = self.selected.provider();
                let new = |config| AppState::new(storage.clone(), config).with_selection(selected);
                let (state, listener, socket) = self.serve(new, port);
                let folder = match &database {
                    DatabaseTarget::Sqlite { root } => folder(root),
                    DatabaseTarget::Postgres { .. } => None,
                };
                self.active = Active::Local(Box::new(Local {
                    database,
                    folder,
                    options,
                    storage,
                    reads: Reads::default(),
                    findings,
                    state,
                    listener,
                    socket,
                    mcp,
                }));
            }
            Change::Connect(remote) => {
                self.close().await;
                self.active = Active::Remote(remote);
            }
        }
        if let Active::Local(local) = &self.active {
            local.storage.set_validate_on_load(self.validate_on_load);
        }
        applied
    }

    async fn connect(&self, url: String, password: Option<String>) -> Result<Change, ApplyError> {
        if let Active::Remote(remote) = &self.active {
            if remote.url == url && remote.password == password {
                return Ok(Change::None);
            }
        }
        if self.is_own(&url) {
            return Err(ApplyError::External(own_server()));
        }
        let (source, info) = RemoteSource::connect(&url, password.clone())
            .await
            .map_err(ApplyError::External)?;
        Ok(Change::Connect(Box::new(Remote {
            source,
            info,
            url,
            password,
        })))
    }

    async fn open(&self, database: DatabaseTarget, mcp: Option<u16>) -> Result<Change, ApplyError> {
        let options = database
            .options()
            .map_err(|error| ApplyError::Database(error.message))?;
        let port = self.port(mcp).await?;
        // Last: nothing after it fails, so an open storage is never given up here.
        let storage = self.open_storage(&options, mcp).await?;
        Ok(Change::Open(Box::new(Opened {
            database,
            options,
            storage,
            port,
            mcp,
        })))
    }

    /// The port to listen on: the one this process holds already, or a new one.
    async fn port(&self, mcp: Option<u16>) -> Result<Option<Port>, ApplyError> {
        let Some(port) = mcp else {
            return Ok(None);
        };
        let held = match &self.active {
            Active::Local(local) if local.mcp == mcp => local.socket.as_ref(),
            _ => None,
        };
        Ok(Some(match held {
            Some(socket) => Port::share(port, socket)?,
            None => Port::bind(port).await?,
        }))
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
                    servers: self.other_servers(mcp).await,
                })
            }
            Some(error) => Err(ApplyError::Database(error.message.clone())),
            None => Err(ApplyError::Database(match options {
                StorageOptions::Sqlite { .. } => error.to_string(),
                // Its own text names the variable `fagent-server` reads.
                StorageOptions::Postgres { .. } => {
                    "PostgreSQL could not be opened. Check the connection URL and access to the \
                     database"
                        .into()
                }
            })),
        }
    }

    /// The servers that may hold a locked data root; this app is not one of them.
    async fn other_servers(&self, mcp: Option<u16>) -> Vec<u16> {
        let mut servers = probe::fagent_ports(mcp, &self.known_ports).await;
        servers.retain(|port| !self.is_own(&format!("http://127.0.0.1:{port}")));
        servers
    }

    /// Replaces the `AppState` over the same `Storage` clone: no reopen, node memory kept.
    async fn restart(&mut self, port: Option<Port>, mcp: Option<u16>) {
        let Active::Local(mut local) = std::mem::replace(&mut self.active, Active::None) else {
            unreachable!("only a local configuration restarts");
        };
        retire(local.listener.take(), &local.state).await;
        // An agent's call that was still running commits all the same: the tabs hear of it.
        let next = |config| AppState::replacing(&local.state, config);
        (local.state, local.listener, local.socket) = self.serve(next, port);
        local.mcp = mcp;
        self.active = Active::Local(local);
    }

    /// Makes the first `Config`, which reads the running executable.
    async fn configure(&mut self) -> Result<(), ApplyError> {
        if self.config.is_none() {
            let workspace = self.workspace.clone();
            let config = tokio::task::spawn_blocking(move || {
                Config::for_backend(workspace, 0, RenderBackend::Vello)
            });
            // An app that was replaced while it runs, for example.
            let unreadable = "The app's own program file cannot be read. Start the app again";
            let config = config.await;
            self.config = Some(config.map_err(|_| ApplyError::Database(unreadable.into()))?);
        }
        Ok(())
    }

    /// The `state` for the configuration, serving `port` when there is one.
    fn serve(
        &self,
        state: impl FnOnce(Config) -> AppState,
        port: Option<Port>,
    ) -> (AppState, Option<ServerHandle>, Option<TcpListener>) {
        let address = port.as_ref().and_then(|port| port.socket.local_addr().ok());
        let mut config = self.config.clone().expect("prepared before it is served");
        let number = address.map_or(0, |address| address.port());
        config.base_url = format!("http://127.0.0.1:{number}");
        let state = state(config);
        let (handle, socket) = port
            .map(|port| {
                let handle = ServerHandle::serve(port.listener, state.clone());
                (handle, port.socket)
            })
            .unzip();
        (state, handle, socket)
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

/// Tells a folder from every other one, also after it was moved within its disk.
type Folder = (u64, u64);

#[cfg(unix)]
fn folder(root: &Path) -> Option<Folder> {
    use std::os::unix::fs::MetadataExt;
    let metadata = root.metadata().ok()?;
    Some((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn folder(_: &Path) -> Option<Folder> {
    None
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

/// Said when External mode is pointed at this app.
pub fn own_server() -> SourceError {
    let message = "This is the app's own MCP server, which External mode turns off. Use Local mode";
    SourceError::new("OWN_SERVER", message)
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// The settings page asks about open tabs by the same rule (`Draft::switches`).
    #[test]
    fn a_folder_written_differently_is_the_same_database() {
        let dir = tempfile::tempdir().unwrap();
        let (root, link) = (dir.path().join("root"), dir.path().join("link"));
        std::fs::create_dir(&root).unwrap();
        std::os::unix::fs::symlink(&root, &link).unwrap();
        let postgres = |url: &str, root: &Path| DatabaseTarget::Postgres {
            config: PostgresTarget {
                url: url.into(),
                schema: "s".into(),
                pool_size: 1,
                connect_timeout: Duration::ZERO,
                statement_timeout: Duration::ZERO,
                lock_timeout: Duration::ZERO,
                operation_timeout: Duration::ZERO,
            },
            root: root.into(),
        };
        let sqlite = |root: &Path| DatabaseTarget::Sqlite { root: root.into() };
        let one = postgres("postgresql://one/fagent", &root);
        assert!(sqlite(&root).serves(&sqlite(&link)));
        assert!(one.serves(&postgres("postgresql://one/fagent", &link)));
        assert!(!one.serves(&postgres("postgresql://two/fagent", &root)));
        assert!(!one.serves(&postgres("postgresql://one/fagent", dir.path())));
        assert!(!one.serves(&sqlite(&root)) && !sqlite(&root).serves(&one));
    }
}
