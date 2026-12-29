//! A project leaves the RAM for good, whatever the app was reading of it at that moment. The
//! storage is one whose reads of a project take as long as the test wants.
use super::{tests::channel, *};
use crate::{
    source::{Findings, LocalSource, Reads},
    tab::fixture,
};
use fagent_server::{AppState, Config, RenderBackend};
use fagent_storage::{
    Asset, BatchFileRequest, BatchRequest, BatchResult, Commit, DryRunResult, Font,
    ImportAssetRequest, ImportAssetResult, ImportAssetsRequest, ImportAssetsResult, ProjectMeta,
    ReadView, ResidentMemory, ResidentProject, Snapshot, SnapshotCacheIdentity, Storage,
    StorageBackend,
};
use serde_json::{json, Value};
use std::sync::{Condvar, Mutex};

type Stored<T> = fagent_storage::Result<T>;

#[derive(Default)]
struct Memory {
    /// What happened, in order.
    log: Vec<&'static str>,
    loaded: bool,
    /// Reads wait in the middle until this is false.
    slow: bool,
    /// What the project list says.
    revision: u64,
    /// The project list fails.
    no_list: bool,
}

#[derive(Default)]
struct Slow {
    memory: Mutex<Memory>,
    changed: Condvar,
}

impl Slow {
    fn set_slow(&self, slow: bool) {
        if let Ok(mut memory) = self.memory.lock() {
            memory.slow = slow;
        }
        self.changed.notify_all();
    }

    /// As when an agent commits.
    fn set_revision(&self, revision: u64) {
        self.memory.lock().unwrap().revision = revision;
    }

    fn log(&self) -> Vec<&'static str> {
        self.memory.lock().unwrap().log.clone()
    }

    async fn until(&self, what: &str, done: impl Fn(&Memory) -> bool) {
        for _ in 0..2000 {
            if done(&self.memory.lock().unwrap()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("{what}: {:?}", self.log());
    }
}

/// The backend of `Slow`, which the test keeps as well.
struct Backed(Arc<Slow>);

impl StorageBackend for Backed {
    fn latest_view(&self, project: &str) -> Stored<(Arc<ReadView>, Option<SnapshotCacheIdentity>)> {
        let mut memory = self.0.memory.lock().unwrap();
        memory.log.push("read begins");
        while memory.slow {
            memory = self.0.changed.wait(memory).unwrap();
        }
        memory.log.push("read ends");
        memory.loaded = true;
        let nodes = json!([fixture::node("page", None, "page", json!({}))]);
        let json = fixture::snapshot(project, "P", 1, nodes);
        Ok((Document::parse(&json).unwrap().view().clone(), None))
    }
    fn unload_project(&self, _: &str) -> bool {
        let mut memory = self.0.memory.lock().unwrap();
        memory.log.push("unloaded");
        std::mem::take(&mut memory.loaded)
    }
    fn resident_memory(&self) -> ResidentMemory {
        let loaded = self.0.memory.lock().unwrap().loaded;
        let project = loaded.then(|| ResidentProject {
            project_id: "p".into(),
            bytes: 9 << 20,
        });
        ResidentMemory {
            projects: project.into_iter().collect(),
            ..ResidentMemory::default()
        }
    }
    fn project_meta(&self, _: &str) -> Stored<ProjectMeta> {
        Err(fagent_storage::StorageError::new("STORAGE_BUSY", "busy"))
    }
    fn list_projects(&self) -> Stored<Vec<ProjectMeta>> {
        let memory = self.0.memory.lock().unwrap();
        if memory.no_list {
            return Err(fagent_storage::StorageError::new("STORAGE_BUSY", "busy"));
        }
        let project = json!({"projectId":"p","slug":"p","name":"P","schemaVersion":4,
            "revision":memory.revision});
        Ok(vec![serde_json::from_value(project).unwrap()])
    }
    fn create_project(&self, _: &str, _: &str) -> Stored<ProjectMeta> {
        unreachable!()
    }
    fn snapshot(&self, _: &str) -> Stored<Snapshot> {
        unreachable!()
    }
    fn apply_batch(&self, _: &str, _: BatchRequest) -> Stored<BatchResult> {
        unreachable!()
    }
    fn dry_run_batch(&self, _: &str, _: BatchRequest) -> Stored<DryRunResult> {
        unreachable!()
    }
    fn commits_after(&self, _: &str, _: u64, _: usize) -> Stored<Vec<Commit>> {
        unreachable!()
    }
    fn import_asset(&self, _: &str, _: ImportAssetRequest) -> Stored<ImportAssetResult> {
        unreachable!()
    }
    fn import_assets(&self, _: &str, _: ImportAssetsRequest) -> Stored<ImportAssetsResult> {
        unreachable!()
    }
    fn read_asset(&self, _: &str, _: &str) -> Stored<(Asset, Vec<u8>)> {
        unreachable!()
    }
    fn read_font(&self, _: &str, _: &str) -> Stored<(Font, String, Vec<u8>)> {
        unreachable!()
    }
    fn read_batch_file_operations(&self, _: &str, _: &BatchFileRequest) -> Stored<Value> {
        unreachable!()
    }
}

struct Test {
    worker: Worker,
    slow: Arc<Slow>,
    reads: Reads,
    messages: mpsc::UnboundedReceiver<Message>,
    _dir: tempfile::TempDir,
}

/// A test that fails would otherwise wait for its read for ever: the runtime ends with it.
impl Drop for Test {
    fn drop(&mut self) {
        self.slow.set_slow(false);
    }
}

impl Test {
    fn new() -> Self {
        let (notify, messages) = channel();
        let dir = tempfile::tempdir().unwrap();
        let mut test = Self {
            worker: tests::worker(dir.path(), notify),
            slow: Arc::default(),
            reads: Reads::default(),
            messages,
            _dir: dir,
        };
        test.replace_source();
        test
    }

    /// As after the MCP switch: another source over the same storage.
    fn replace_source(&mut self) {
        let config = Config::for_backend("no-workspace".into(), 0, RenderBackend::Vello);
        let storage = Storage::new(Backed(self.slow.clone()));
        let findings = Findings::of(&storage);
        let state = AppState::new(storage, config);
        let source = LocalSource::new(state, self.reads.clone(), findings);
        self.worker.source = Some(Arc::new(source));
    }

    /// The library asks for a cover of `revision` that may load the project.
    fn cover(&mut self, revision: u64) {
        let request = Request {
            project: "p".into(),
            revision,
            shown: None,
            kept_only: false,
        };
        let source = self.worker.source.clone().unwrap();
        let notify = self.worker.notify.clone();
        self.worker.covers.make(source, "c", request, notify);
    }

    /// Long enough for whatever would go on in the background.
    async fn rest() {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    async fn is_unloaded_last(&mut self) {
        self.slow.set_slow(false);
        let unloaded = |memory: &Memory| memory.log.contains(&"unloaded");
        self.slow.until("the project leaves", unloaded).await;
        Self::rest().await;
        assert_eq!(self.slow.log(), ["read begins", "read ends", "unloaded"]);
        while let Ok(message) = self.messages.try_recv() {
            assert!(!matches!(message, Message::Snapshot { .. }), "for no tab");
        }
    }
}

const READS: fn(&Memory) -> bool = |memory| memory.log.contains(&"read begins");

#[tokio::test(flavor = "multi_thread")]
async fn a_read_that_its_watcher_left_behind_does_not_load_the_project_again() {
    let mut test = Test::new();
    test.slow.set_slow(true);
    test.worker.watch("p".into());
    test.slow.until("the tab reads", READS).await;
    // The tab closes, which stops the watcher but not the read.
    test.worker.watches.remove("p");
    test.worker.unload("p".into());
    Test::rest().await;
    assert_eq!(test.slow.log(), ["read begins"], "it waits for the read");
    test.is_unloaded_last().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_of_the_source_before_does_not_either() {
    let mut test = Test::new();
    test.slow.set_slow(true);
    test.worker.watch("p".into());
    test.slow.until("the tab reads", READS).await;
    test.worker.watches.clear();
    test.replace_source();
    test.worker.unload("p".into());
    Test::rest().await;
    assert_eq!(test.slow.log(), ["read begins"]);
    test.is_unloaded_last().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cover_that_was_stopped_does_not_either() {
    let mut test = Test::new();
    test.slow.set_slow(true);
    test.cover(1);
    test.slow.until("the cover reads", READS).await;
    test.worker.covers.stop();
    test.worker.unload("p".into());
    Test::rest().await;
    assert_eq!(test.slow.log(), ["read begins"]);
    test.is_unloaded_last().await;
}

/// The library knows the revision a project left at only from a list, which can be from before
/// the last commit: it was on its way, or the unload waited for a read.
#[tokio::test(flavor = "multi_thread")]
async fn a_cover_of_what_was_committed_before_the_project_left_does_not_either() {
    let mut test = Test::new();
    test.slow.set_revision(10);
    test.slow.set_slow(true);
    test.worker.watch("p".into());
    test.slow.until("the tab reads", READS).await;
    test.worker.unload("p".into());
    test.slow.set_revision(11);
    test.cover(11);
    Test::rest().await;
    assert_eq!(test.slow.log(), ["read begins"]);
    test.is_unloaded_last().await;
    test.cover(11);
    test.is_unloaded_last().await;
    // An agent has loaded and changed it since.
    test.cover(12);
    let read = |memory: &Memory| memory.log.len() == 5;
    test.slow.until("the cover reads", read).await;
}

/// So does the user: its cover is drawn again as before.
#[tokio::test(flavor = "multi_thread")]
async fn a_project_opened_after_it_left_may_be_loaded_for_its_cover() {
    let mut test = Test::new();
    test.slow.set_revision(10);
    test.worker.unload("p".into());
    let unloaded = |memory: &Memory| memory.log == ["unloaded"];
    test.slow.until("the project leaves", unloaded).await;
    test.worker.watch("p".into());
    let read = |memory: &Memory| memory.log.len() == 3;
    test.slow.until("the tab reads", read).await;
    test.cover(10);
    let read = |memory: &Memory| memory.log.len() == 5;
    test.slow.until("the cover reads", read).await;
}

/// Another database was open meanwhile: whoever comes back to this one starts anew.
#[tokio::test(flavor = "multi_thread")]
async fn a_switch_forgets_what_was_unloaded() {
    let mut test = Test::new();
    test.slow.set_revision(10);
    test.worker.unload("p".into());
    let unloaded = |memory: &Memory| memory.log == ["unloaded"];
    test.slow.until("the project leaves", unloaded).await;
    test.worker.release();
    test.replace_source();
    test.cover(10);
    let read = |memory: &Memory| memory.log.len() == 3;
    test.slow.until("the cover reads", read).await;
}

/// Then only the library knows a revision, and its cover must not stay old for ever.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_that_fails_after_an_unload_holds_up_no_cover() {
    let mut test = Test::new();
    test.slow.memory.lock().unwrap().no_list = true;
    test.worker.unload("p".into());
    let unloaded = |memory: &Memory| memory.log == ["unloaded"];
    test.slow.until("the project leaves", unloaded).await;
    Test::rest().await;
    test.cover(11);
    let read = |memory: &Memory| memory.log.len() == 3;
    test.slow.until("the cover reads", read).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unload_ends_the_watcher_itself() {
    let mut test = Test::new();
    test.worker.watch("p".into());
    let loaded = |memory: &Memory| memory.loaded;
    test.slow.until("the tab has the project", loaded).await;
    test.worker.unload("p".into());
    assert!(test.worker.watches.is_empty());
    let gone = |memory: &Memory| memory.log.last() == Some(&"unloaded");
    test.slow.until("the project leaves", gone).await;
    Test::rest().await;
    assert_eq!(test.slow.log().last(), Some(&"unloaded"));
}

/// The covers tell commits after it from those before by the first list that follows.
#[tokio::test(flavor = "multi_thread")]
async fn the_list_is_read_again_for_a_project_that_leaves() {
    let mut test = Test::new();
    test.worker.unload("p".into());
    let listed =
        async { while !matches!(test.messages.recv().await, Some(Message::Projects(Ok(_)))) {} };
    let listed = tokio::time::timeout(Duration::from_secs(5), listed);
    listed.await.expect("the list in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_that_is_opened_again_meanwhile_stays() {
    let mut test = Test::new();
    test.slow.set_slow(true);
    test.worker.watch("p".into());
    test.slow.until("the tab reads", READS).await;
    test.worker.unload("p".into());
    Test::rest().await;
    test.worker.watch("p".into());
    let twice = |memory: &Memory| memory.log.len() == 2;
    // The new tab waits neither for the unload nor for the first read.
    test.slow.until("the new tab reads", twice).await;
    test.slow.set_slow(false);
    let read = |memory: &Memory| memory.log.len() == 4;
    test.slow.until("both have read", read).await;
    Test::rest().await;
    assert!(!test.slow.log().contains(&"unloaded"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_window_hears_at_once_that_a_project_came_and_left() {
    let mut test = Test::new();
    test.worker.meter.watch(Watched::Total);
    let source = test.worker.source.clone().unwrap();
    let notify = test.worker.notify.clone();
    test.worker.meter.follow(source, notify);
    let mut totals = Vec::new();
    for turn in 0..3 {
        match turn {
            0 => {}
            1 => test.worker.watch("p".into()),
            _ => test.worker.unload("p".into()),
        }
        // Far less than the meter's own pause.
        let next = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Some(Message::Memory(usage)) = test.messages.recv().await {
                    return usage.total.to_string();
                }
            }
        });
        totals.push(next.await.expect("the total in time"));
    }
    assert_eq!(totals, ["0 MB", "9 MB", "0 MB"]);
}
