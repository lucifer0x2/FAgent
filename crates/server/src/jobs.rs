mod admission;
mod export;
mod export_files;
mod export_fonts;
mod export_resources;
mod export_scope;
mod export_store;
mod export_svg;
mod input;
mod native;
mod pace;
mod painter;
pub(crate) mod pictures;
mod png;
mod prepared;
mod queue;
mod record;
mod resource_bytes;
mod retain;
mod runner;
mod shared;
mod states;
mod stop;
mod subtree;
mod undrawn;
mod wait;
use crate::{
    error::{ApiError, Result},
    state::Config,
    text_diagnostics::Warnings,
};
use admission::Reuse;
use axum::body::Bytes;
pub(crate) use export::check_budget as check_export_bytes;
pub use export::{ExportSetting, ExportSpec};
pub use export_store::ExportRetention;
use fagent_storage::Storage;
pub(crate) use prepared::Prepared;
use queue::{Priority, Queue};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::VecDeque,
    sync::{atomic::AtomicBool, Arc},
};
pub(crate) use stop::STOPPED;
use tokio::sync::{broadcast, mpsc, watch, Mutex};
pub use wait::MAX_WAIT_MS;

fn default_name() -> String {
    "default".into()
}
fn one() -> f64 {
    1.0
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SceneRequest {
    pub frame_id: String,
    pub revision: u64,
    pub width: f64,
    pub height: f64,
    #[serde(default = "default_name")]
    pub theme: String,
    #[serde(default = "default_name")]
    pub state: String,
    #[serde(default = "one")]
    pub scale: f64,
}
struct Entry {
    key: String,
    /// `Prepared::scene`: jobs with the same value compute the same scene.
    scene: String,
    value: Value,
    png: Option<Bytes>,
    /// A requested render created or reused this job, so a caller may still read it by ID.
    requested: bool,
    /// A finished export's files until `record` publishes them to `Table::exports`.
    files: Vec<export::StoredFile>,
    /// Text that is meant to overflow, for the warnings about a picture.
    overflow: Vec<String>,
    /// Text that a finished job did not measure as it asks, for the same.
    typed: Value,
    /// Warnings about a finished export's node: its record keeps no scene to find them in.
    warnings: Option<Warnings>,
    pictures: pictures::Pictures,
}
/// Job records and the queue share one lock, so a queued job always has its record.
#[derive(Default)]
struct Table {
    /// The one that was last asked for is the last.
    entries: VecDeque<Entry>,
    queue: Queue,
    pace: pace::Pace,
    /// Ready export files, retained apart from `entries`.
    exports: export_store::ExportStore,
}
pub struct Jobs {
    table: Mutex<Table>,
    /// Wakes the render loop; dropping it with `Jobs` ends the loop.
    doorbell: mpsc::Sender<()>,
    config: Arc<Config>,
    /// Bumped after every job leaves `pending`, and when one leaves the queue to run; `wait`
    /// and `room` park on it.
    done: watch::Sender<u64>,
    /// Set by `stop`: nothing more is admitted and the runner exits after its current job.
    stopping: AtomicBool,
    /// Becomes true when the render loop has exited (see `stop`).
    runner_exit: watch::Receiver<bool>,
}
impl Jobs {
    pub fn start(
        config: Arc<Config>,
        events: broadcast::Sender<Value>,
        store: impl Into<Storage>,
    ) -> Arc<Self> {
        let (doorbell, rings) = mpsc::channel(1);
        let (exited, runner_exit) = watch::channel(false);
        let jobs = Arc::new(Self {
            table: Mutex::new(Table {
                exports: export_store::ExportStore::new(config.export_files),
                ..Table::default()
            }),
            doorbell,
            config: config.clone(),
            done: watch::channel(0).0,
            stopping: AtomicBool::new(false),
            runner_exit,
        });
        runner::spawn(
            Arc::downgrade(&jobs),
            rings,
            config,
            events,
            store.into(),
            exited,
        );
        jobs
    }
    async fn admit_one(
        &self,
        prepared: Prepared,
        reuse: Reuse,
        priority: Priority,
    ) -> Result<Value> {
        let mut guard = self.table.lock().await;
        self.check_running()?;
        guard.expire_exports();
        let value = guard.admit(prepared, reuse, priority)?;
        drop(guard);
        // Full means a ring is already pending; the loop drains the queue on it.
        let _ = self.doorbell.try_send(());
        Ok(value)
    }
    pub async fn get(&self, id: &str) -> Result<Value> {
        let mut table = self.table.lock().await;
        table.expire_exports();
        table
            .entries
            .iter()
            .find(|e| e.value["jobId"] == id)
            .map(|e| e.value.clone())
            .ok_or_else(|| ApiError::new("JOB_NOT_FOUND", "Render job is unavailable"))
    }
    /// The owning project of a job record or of an export whose files outlived it.
    pub(crate) async fn project_id(&self, id: &str) -> Result<String> {
        let mut table = self.table.lock().await;
        table.expire_exports();
        table
            .owner(id)
            .ok_or_else(|| ApiError::new("JOB_NOT_FOUND", "Render job is unavailable"))
    }
    /// Warnings about what the PNG of ready job `id` shows, node `node_id`; `None` when the
    /// record is gone.
    pub(crate) async fn warnings(&self, id: &str, node_id: &str) -> Option<Warnings> {
        let table = self.table.lock().await;
        let entry = table.entries.iter().find(|e| e.value["jobId"] == id)?;
        let scene = entry.value.get("scene");
        let found = || {
            let warnings = crate::text_diagnostics::warnings;
            scene.map(|scene| warnings(scene, node_id, &entry.overflow, &entry.typed))
        };
        entry.warnings.clone().or_else(found)
    }
    /// The PNG of ready job `id`, sharing the bytes of its record.
    pub async fn image(&self, id: &str) -> Result<Bytes> {
        let table = self.table.lock().await;
        let e = table
            .entries
            .iter()
            .find(|e| e.value["jobId"] == id)
            .ok_or_else(|| ApiError::new("JOB_NOT_FOUND", "Render job is unavailable"))?;
        e.png.clone().ok_or_else(|| {
            ApiError::new(
                "IMAGE_NOT_READY",
                "Strict PNG export is pending or failed; inspect job error",
            )
        })
    }
}
