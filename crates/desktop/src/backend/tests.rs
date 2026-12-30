//! The background half against a source that fails for a moment.
use super::*;
use crate::{
    board::ResourceKind,
    source::{Change, Design, SnapshotRead},
    tab::fixture,
};
use futures_util::{future::BoxFuture, stream::BoxStream, FutureExt};
use serde_json::json;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex,
};

/// Its database is busy for the first `failures` reads of a project, then it answers.
struct Busy {
    failures: Mutex<usize>,
    /// Images asked for. None ever arrives.
    images: AtomicUsize,
    /// Snapshots are always there; only fonts and images fail.
    snapshots: bool,
}

impl Busy {
    fn new(failures: usize, snapshots: bool) -> Arc<Self> {
        let failures = Mutex::new(failures);
        Arc::new(Self {
            failures,
            images: AtomicUsize::new(0),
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
        let design = Design::Json(fixture::snapshot(project, "P", 1, nodes));
        let etag = String::new();
        async move { read.map(|()| SnapshotRead::Snapshot { design, etag }) }.boxed()
    }

    fn font<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Vec<u8>, SourceError>> {
        let read = self.read();
        async move { read.map(|()| fixture::FONT_BYTES.to_vec()) }.boxed()
    }

    fn asset<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Vec<u8>, SourceError>> {
        self.images.fetch_add(1, Ordering::Relaxed);
        futures_util::future::pending().boxed()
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

pub(super) fn channel() -> (Notify, mpsc::UnboundedReceiver<Message>) {
    let (sender, receiver) = mpsc::unbounded_channel();
    let notify = move |message| {
        let _ = sender.send(message);
    };
    (Arc::new(notify), receiver)
}

/// A worker whose source the test chooses.
pub(super) fn worker(dir: &std::path::Path, notify: Notify) -> Worker {
    let service = Service::new("no-workspace".into());
    let secrets = Arc::new(crate::secrets::MemorySecrets::default());
    let (_, sent) = state::channel(Sent::default());
    Worker::new(service, secrets, dir.into(), notify, sent)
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

#[test]
fn a_revision_with_something_unknown_is_told_apart_from_no_project_at_all() {
    let nodes = json!([fixture::node("page", None, "hologram", json!({}))]);
    let newer = fixture::snapshot("p", "P", 7, nodes);
    let (revision, message) = watch::read("p".into(), Design::Json(newer)).unwrap();
    assert_eq!(revision, 7, "it is followed on from there");
    let Message::Unreadable { error, .. } = message else {
        panic!("there is nothing to show")
    };
    assert_eq!(error, "Invalid or unsupported JSON data");
    let error = watch::read("p".into(), Design::Json("<html>".into()));
    assert_eq!(error.err().unwrap().code, "INVALID_RESPONSE");
}

#[tokio::test]
async fn a_font_that_was_not_there_for_a_moment_is_asked_for_again() {
    let (notify, mut messages) = channel();
    let dir = tempfile::tempdir().unwrap();
    let mut worker = worker(dir.path(), notify);
    let resource = Resource {
        kind: ResourceKind::Font,
        id: fixture::FONT.into(),
        hash: String::new(),
    };
    for (failures, arrives) in [(1, true), (fetch::REFETCH.len() + 1, false)] {
        worker.source = Some(Busy::new(failures, true));
        worker.fetch("p".into(), resource.clone(), None);
        let Message::Font { bytes, .. } = next(&mut messages).await else {
            panic!("a font")
        };
        assert_eq!(bytes.is_some(), arrives, "{failures} failures");
    }
}

/// The board and covers get the pixels that an export has, to the bit.
#[test]
fn an_adjusted_image_has_its_sliders_in_its_pixels() {
    let png = {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, 2, 1);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        let pixels = [200, 60, 30, 255, 20, 90, 220, 128];
        writer.write_image_data(&pixels).unwrap();
        drop(writer);
        out
    };
    let digest = <sha2::Sha256 as sha2::Digest>::digest(&png);
    let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    let of = |id: &str| {
        let (kind, id, hash) = (ResourceKind::Image, id.to_owned(), hash.clone());
        let image = Resource { kind, id, hash };
        assert_eq!(image.source(), "photo");
        fetch::decode(&png, &image, "image/png").unwrap().rgba
    };
    let plain = of("photo");
    assert_eq!(plain[..4], [200, 60, 30, 255]);
    let key = "photo?0.25,0,-1,0,0,0,0";
    let mut expected = plain.clone();
    fagent_paint_vello::adjust(key, &mut expected);
    assert_eq!(of(key), expected);
    assert!(
        expected[0] == expected[1] && expected[0] > 60,
        "{expected:?}"
    );
}

/// A page asks for all its images at once, and few are fetched at a time.
#[tokio::test]
async fn the_images_of_a_closed_tab_hold_up_no_other_one() {
    let (notify, mut messages) = channel();
    let dir = tempfile::tempdir().unwrap();
    let mut worker = worker(dir.path(), notify);
    let source = Busy::new(0, true);
    worker.source = Some(source.clone());
    let wanted = |kind, id: &str| Resource {
        kind,
        id: id.into(),
        hash: String::new(),
    };
    for end in [Worker::close, |worker: &mut Worker, project: &str| {
        worker.unload(project.into());
    }] {
        for image in 0..4 * FETCHES {
            let image = wanted(ResourceKind::Image, &image.to_string());
            worker.fetch("closed".into(), image, Some("image/png".into()));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(source.images.swap(0, Ordering::Relaxed), FETCHES);
        end(&mut worker, "closed");
        worker.fetch("p".into(), wanted(ResourceKind::Font, fixture::FONT), None);
        let font = async {
            loop {
                match next(&mut messages).await {
                    Message::Font { project, .. } => return project,
                    Message::Image { .. } => panic!("nobody waits for it"),
                    _ => {}
                }
            }
        };
        assert_eq!(font.await, "p");
        assert_eq!(source.images.load(Ordering::Relaxed), 0);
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
            kept_only: false,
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
