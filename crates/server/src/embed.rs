//! The API a host process uses to run FAgent in process (the `fagent-server` binary and the
//! desktop app): open storage from typed options, probe storage and ports without writing,
//! start and stop listeners on the host's tokio runtime, read projects for a viewer in the same
//! process, see and unload what node memory holds, and tell agents what is selected in its window.
//!
//! A host owns one `Storage` and builds an `AppState` (and its render-job runner) over it. To
//! change the listener, it stops the `ServerHandle`, stops the jobs (`AppState::stop_jobs`) and
//! builds a new `AppState` over a clone of the same `Storage`.
mod handle;
mod port;
mod probe;
mod storage_options;
mod viewer;

pub use crate::selection::{Selection, SelectionProvider};
pub use fagent_storage::{ResidentMemory, ResidentProject};
pub use handle::{ServerHandle, Stopped, SHUTDOWN_GRACE};
pub use port::{fagent_info, port_probe, FagentInfo, PortStatus, SERVER_NAME, SERVER_VERSION};
pub use probe::{probe_postgres, probe_sqlite, PostgresProbe, SqliteProbe};
pub use storage_options::{OpenError, StorageOptions};
pub use viewer::{LocalViewer, ProjectChange, ViewRead};
