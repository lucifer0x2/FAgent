//! Which covers stay on disk: only one that would look the same if it was drawn again.
use super::{super::tests::channel, *};
use crate::{
    source::{Change, Design, Export, ProjectRef, Result},
    tab::fixture,
};
use futures_util::{future::BoxFuture, stream::BoxStream};
use serde_json::json;
use std::sync::Mutex;

/// One frame with an image, whose file is missing for the first `missing` reads.
struct Album {
    missing: Mutex<usize>,
}

impl Album {
    fn new(missing: usize) -> Arc<Self> {
        let missing = Mutex::new(missing);
        Arc::new(Self { missing })
    }
}

impl Source for Album {
    fn projects(&self) -> BoxFuture<'_, Result<Vec<ProjectRef>>> {
        unreachable!()
    }

    fn snapshot<'a>(
        &'a self,
        project: &'a str,
        _: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SnapshotRead>> {
        let photo = json!({"assetId":"photo","width":30,"height":20});
        let nodes = json!([
            fixture::node("page", None, "page", json!({})),
            fixture::node(
                "card",
                Some("page"),
                "frame",
                json!({"width":300,"height":200})
            ),
            fixture::node("photo", Some("card"), "image", photo),
        ]);
        let design = Design::Json(fixture::snapshot(project, "P", 1, nodes));
        let etag = String::new();
        Box::pin(async { Ok(SnapshotRead::Snapshot { design, etag }) })
    }

    fn font<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        unreachable!()
    }

    fn asset<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        let mut missing = self.missing.lock().unwrap();
        let read = match *missing {
            // These bytes will never be the image.
            0 => Ok(Vec::new()),
            _ => Err(SourceError::new("ASSET_MISSING", "The file is not there")),
        };
        *missing = missing.saturating_sub(1);
        Box::pin(async { read })
    }

    fn export<'a>(&'a self, _: &'a Export) -> BoxFuture<'a, Result<Vec<u8>>> {
        unreachable!()
    }

    fn follow(&self, _: &str, _: u64) -> BoxStream<'static, Change> {
        unreachable!()
    }

    fn workspace(&self) -> BoxStream<'static, ()> {
        unreachable!()
    }
}

/// Makes the cover of the only revision: what arrives, and what is on disk then.
async fn made(covers: &mut Covers, source: Arc<Album>) -> (Cover, Option<Cover>) {
    let (notify, mut messages) = channel();
    let request = Request {
        project: "p".into(),
        revision: 1,
        shown: None,
        kept_only: false,
    };
    covers.make(source, "c", request, notify);
    let answer = tokio::time::timeout(Duration::from_secs(20), messages.recv()).await;
    let Ok(Some(Message::Cover { cover, last, .. })) = answer else {
        panic!("a cover")
    };
    assert!(last);
    let kept = covers.cache.read(&Key::new("c", "p"));
    (cover.expect("nothing fails"), kept)
}

#[tokio::test]
async fn a_cover_without_an_image_whose_file_is_missing_is_drawn_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut covers = Covers::new(dir.path());
    let source = Album::new(1);
    let (shown, kept) = made(&mut covers, source.clone()).await;
    assert!(shown.picture.is_some(), "the rest is shown meanwhile");
    assert_eq!(kept, None);
    let (shown, kept) = made(&mut covers, source).await;
    assert_eq!(kept, Some(shown));
}

#[tokio::test]
async fn a_cover_that_took_too_long_is_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut covers = Covers::new(dir.path());
    covers.max_compute = Duration::ZERO;
    let (shown, kept) = made(&mut covers, Album::new(0)).await;
    assert!(shown.skipped && shown.picture.is_none());
    assert_eq!(kept, None);
    // The next launch, with nothing else to do.
    let mut covers = Covers::new(dir.path());
    let (shown, kept) = made(&mut covers, Album::new(0)).await;
    assert!(shown.picture.is_some());
    assert_eq!(kept, Some(shown));
}
