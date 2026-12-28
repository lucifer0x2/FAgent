//! The background half against a source that fails for a moment.
use super::*;
use crate::{
    source::{Change, SnapshotRead},
    tab::fixture,
};
use futures_util::{future::BoxFuture, stream::BoxStream, FutureExt};
use serde_json::json;
use std::sync::Mutex;

/// Its database is busy for the first `failures` reads of a project, then it answers.
struct Busy {
    failures: Mutex<usize>,
    /// Snapshots are always there; only fonts and images fail.
    snapshots: bool,
}

impl Busy {
    fn new(failures: usize, snapshots: bool) -> Arc<Self> {
        let failures = Mutex::new(failures);
        Arc::new(Self {
            failures,
            snapshots,
        })
    }

    fn read(&self) -> Result<(), SourceError> {
        let mut left = self.failures.lock().unwrap();
        if *left == 0 {
            return Ok(());
        }
        *left -= 1;
        Err(SourceError::new(
            "STORAGE_BUSY",
            "retry after a short delay",
        ))
    }
}

impl Source for Busy {
    fn projects(&self) -> BoxFuture<'_, Result<Vec<ProjectRef>, SourceError>> {
        async { Ok(Vec::new()) }.boxed()
    }

    fn snapshot<'a>(
        &'a self,
        project: &'a str,
        _: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SnapshotRead, SourceError>> {
        let read = if self.snapshots { Ok(()) } else { self.read() };
        let nodes = json!([
            fixture::node("page", None, "page", json!({})),
            fixture::node(
                "card",
                Some("page"),
                "frame",
                json!({"width":300,"height":200})
            ),
            fixture::node(
                "title",
                Some("card"),
                "text",
                json!({"text":"Hi","width":100,
                "height":20,"fontId":fixture::FONT,"fontSize":14,"lineHeight":20})
            ),
        ]);
        let json = fixture::snapshot(project, "P", 1, nodes);
        let etag = String::new();
        async move { read.map(|()| SnapshotRead::Snapshot { json, etag }) }.boxed()
    }

    fn font<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Vec<u8>, SourceError>> {
        let read = self.read();
        async move { read.map(|()| fixture::FONT_BYTES.to_vec()) }.boxed()
    }

    fn asset<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Vec<u8>, SourceError>> {
        let read = self.read();
        async move { read.map(|()| Vec::new()) }.boxed()
    }

    fn export<'a>(&'a self, _: &'a Export) -> BoxFuture<'a, Result<Vec<u8>, SourceError>> {
        async { Ok(Vec::new()) }.boxed()
    }

    fn follow(&self, _: &str, _: u64) -> BoxStream<'static, Change> {
        futures_util::stream::pending().boxed()
    }

    fn workspace(&self) -> BoxStream<'static, ()> {
        futures_util::stream::pending().boxed()
    }
}

fn channel() -> (Notify, mpsc::UnboundedReceiver<Message>) {
    let (sender, receiver) = mpsc::unbounded_channel();
    let notify = move |message| {
        let _ = sender.send(message);
    };
    (Arc::new(notify), receiver)
}

async fn next(messages: &mut mpsc::UnboundedReceiver<Message>) -> Message {
    let message = tokio::time::timeout(Duration::from_secs(20), messages.recv());
    message.await.expect("a message in time").unwrap()
}

#[tokio::test]
async fn a_tab_follows_on_after_its_database_was_busy() {
    let (notify, mut messages) = channel();
    let mut watch = Watch::default();
    watch.follow("p", Busy::new(1, false), notify);
    let Message::Live {
        live: Live::Failed(error),
        ..
    } = next(&mut messages).await
    else {
        panic!("not lost for good")
    };
    assert_eq!(error.code, "STORAGE_BUSY");
    assert!(matches!(
        next(&mut messages).await,
        Message::Snapshot { .. }
    ));
    let on = next(&mut messages).await;
    assert!(matches!(on, Message::Live { live: Live::On, .. }));
}

#[tokio::test]
async fn a_font_that_was_not_there_for_a_moment_is_asked_for_again() {
    let (notify, mut messages) = channel();
    let (_quits, quit) = state::channel(false);
    let dir = tempfile::tempdir().unwrap();
    let mut worker = Worker {
        service: Service::new("no-workspace".into()),
        secrets: Arc::new(crate::secrets::MemorySecrets::default()),
        config_dir: dir.path().into(),
        notify,
        source: None,
        connection: String::new(),
        covers: Covers::new(dir.path()),
        watches: HashMap::new(),
        fetches: JoinSet::new(),
        slots: Arc::new(Semaphore::new(FETCHES)),
        list: None,
        quit,
    };
    let resource = Resource {
        kind: ResourceKind::Font,
        id: fixture::FONT.into(),
        hash: String::new(),
    };
    for (failures, arrives) in [(1, true), (REFETCH.len() + 1, false)] {
        worker.source = Some(Busy::new(failures, true));
        worker.fetch("p".into(), resource.clone(), None);
        let Message::Font { bytes, .. } = next(&mut messages).await else {
            panic!("a font")
        };
        assert_eq!(bytes.is_some(), arrives, "{failures} failures");
    }
}

#[tokio::test]
async fn a_cover_without_its_font_is_not_kept_when_the_font_may_still_come() {
    let (notify, mut messages) = channel();
    let dir = tempfile::tempdir().unwrap();
    let mut covers = Covers::new(dir.path());
    let source = Busy::new(1, true);
    let mut made = Vec::new();
    for _ in 0..2 {
        let request = Request {
            project: "p".into(),
            revision: 1,
            shown: None,
        };
        covers.make(source.clone(), "c", request, notify.clone());
        let Message::Cover { cover, last, .. } = next(&mut messages).await else {
            panic!("a cover")
        };
        assert!(last);
        made.push(cover.map(|cover| cover.picture.is_some()));
    }
    assert_eq!(made, [None, Some(true)], "asked for again, then drawn");
}
