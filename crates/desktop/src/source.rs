//! Where the viewer's data comes from: one trait, two implementations. The UI does not know
//! which mode it is in.
//!
//! - [`LocalSource`]: this process's own `Storage`, through `fagent_server::embed::LocalViewer`.
//! - [`RemoteSource`]: another FAgent server over its HTTP API and SSE.
use fagent_server::{embed::ResidentMemory, ApiError};
use fagent_storage::{ReadView, StorageError};
use futures_util::{future::BoxFuture, stream::BoxStream};
use serde::Deserialize;
use std::{fmt, sync::Arc};

mod local;
mod remote;
mod sse;

pub use local::{Findings, LocalSource, Reads};
pub use remote::{
    is_exposed, is_loopback, is_same_listener, parse_origin, RemoteInfo, RemoteSource,
};

/// A failed read. `message` is safe to show; it never holds a password or a URL's credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceError {
    /// The server's stable code (`PROJECT_NOT_FOUND`), or one of this crate's
    /// (`SERVER_UNREACHABLE`, `INVALID_RESPONSE`).
    pub code: String,
    pub message: String,
}

pub type Result<T> = std::result::Result<T, SourceError>;

impl SourceError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    /// The server or its database cannot answer now, and may in a moment.
    pub fn is_temporary(&self) -> bool {
        matches!(
            self.code.as_str(),
            "SERVER_UNREACHABLE"
                | "STORAGE_UNAVAILABLE"
                | "STORAGE_BUSY"
                | "HTTP_ERROR"
                | "LOGIN_THROTTLED"
        )
    }
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl From<ApiError> for SourceError {
    fn from(error: ApiError) -> Self {
        Self::new(error.code(), error.message())
    }
}

impl From<StorageError> for SourceError {
    fn from(error: StorageError) -> Self {
        Self::new(&error.code, error.message)
    }
}

/// One entry of the project list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRef {
    pub project_id: String,
    pub slug: String,
    pub name: String,
    pub revision: u64,
}

/// One node of a project as an image file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    pub project: String,
    pub node: String,
    /// The latest revision; a source answers `REVISION_UNAVAILABLE` for any other.
    pub revision: u64,
    pub format: ExportFormat,
    /// The suggested file name, with its extension.
    pub file_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Png,
    Svg,
}

impl ExportFormat {
    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Svg => "SVG",
        }
    }

    /// The file extension, which is also the server's name of the format.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
        }
    }
}

/// A project at one revision, as its source has it.
#[derive(Clone)]
pub enum Design {
    /// The view this process's node memory publishes.
    Shared(Arc<ReadView>),
    /// The object format of a server's snapshot route.
    Json(String),
}

impl fmt::Debug for Design {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shared(view) => write!(f, "Shared(revision {})", view.metadata().revision),
            Self::Json(json) => write!(f, "Json({} bytes)", json.len()),
        }
    }
}

/// A snapshot read that named the validator it already holds.
#[derive(Debug, Clone)]
pub enum SnapshotRead {
    Unchanged,
    Snapshot { design: Design, etag: String },
}

/// Stored data of a project that breaks a rule. The project is shown all the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub revision: u64,
    /// Its message can hold text of the project: it is for the screen, not for a log.
    pub error: SourceError,
    /// The property, as a path into the node.
    pub field: Option<String>,
    pub node: Option<String>,
}

impl From<fagent_storage::Finding> for Finding {
    fn from(finding: fagent_storage::Finding) -> Self {
        let node = finding.error.node.as_ref();
        Self {
            revision: finding.revision,
            field: finding.error.field.clone(),
            node: node.and_then(|node| node.node_id.clone()),
            error: finding.error.into(),
        }
    }
}

/// One message of a followed project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// An external server's event stream is open. The in-process source sends it only after
    /// `Reconnecting`.
    Connected,
    /// The event stream was lost; the source keeps retrying from the last revision.
    Reconnecting,
    /// The project has moved to `revision`; reload its snapshot.
    Revision(u64),
    /// This server sends no live updates to this viewer: show "reload for latest".
    LiveDisabled,
    /// The project can no longer be followed (deleted, or no longer visible here).
    Gone(SourceError),
}

pub trait Source: Send + Sync {
    /// Every project this source shows, in slug order.
    fn projects(&self) -> BoxFuture<'_, Result<Vec<ProjectRef>>>;

    /// The latest revision of a project ID, unless it still has `etag`.
    fn snapshot<'a>(
        &'a self,
        project: &'a str,
        etag: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SnapshotRead>>;

    /// The exact bytes of a registered font. The engine checks them against the manifest hash.
    fn font<'a>(&'a self, project: &'a str, font: &'a str) -> BoxFuture<'a, Result<Vec<u8>>>;

    /// The bytes of an asset. The caller checks them against the manifest hash.
    fn asset<'a>(&'a self, project: &'a str, asset: &'a str) -> BoxFuture<'a, Result<Vec<u8>>>;

    /// The bytes of a node's image file, computed by the source's own export backend.
    fn export<'a>(&'a self, export: &'a Export) -> BoxFuture<'a, Result<Vec<u8>>>;

    /// Changes after `revision`, replayed and then live. Ends when the source is replaced (the
    /// follower continues on the new one from its last revision) and after `LiveDisabled` or
    /// `Gone`.
    fn follow(&self, project: &str, revision: u64) -> BoxStream<'static, Change>;

    /// What the validation of a project finds once it is loaded, where the settings want it:
    /// what is known already, and then what is new. Another process keeps it for itself.
    fn findings(&self, _project: &str) -> BoxStream<'static, Finding> {
        Box::pin(futures_util::stream::empty())
    }

    /// One item whenever the project list may have changed.
    fn workspace(&self) -> BoxStream<'static, ()>;

    /// The projects in this process's RAM; `None` when another process has them. It only reads
    /// counters and never waits.
    fn memory(&self) -> Option<ResidentMemory> {
        None
    }

    /// Drops a project from RAM, once every read of it by this app is over: none of them loads
    /// it again afterwards. The next one does.
    fn unload<'a>(&'a self, _project: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}
