//! Makes one library cover at a time: from the disk cache, else from the project's snapshot.
//! The source is only held between the steps, never on a blocking thread, so a stopped job
//! does not keep a database open.
use super::{decode, Message, Notify};
use crate::{
    board::ResourceKind,
    covers::{
        cache::{Cache, Key},
        picture::{Sketch, Start, Step},
        Cover, Request,
    },
    source::{SnapshotRead, Source, SourceError},
};
use std::{path::Path, sync::Arc, time::Duration};
use tokio::{
    sync::Semaphore,
    task::{spawn_blocking, JoinHandle},
};

/// Bound on one cover, its reads included: a server that hangs must not hold up the others.
const TIMEOUT: Duration = Duration::from_secs(90);

pub(super) struct Covers {
    cache: Cache,
    /// Held by every blocking step, also of a stopped job: two never compute at once.
    slot: Arc<Semaphore>,
    job: Option<JoinHandle<()>>,
}

impl Drop for Covers {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Covers {
    pub(super) fn new(config_dir: &Path) -> Self {
        Self {
            cache: Cache::new(config_dir),
            slot: Arc::new(Semaphore::new(1)),
            job: None,
        }
    }

    /// Stops the current cover and makes `request`'s. Always answers with a last
    /// [`Message::Cover`] unless it is stopped.
    pub(super) fn make(
        &mut self,
        source: Arc<dyn Source>,
        connection: &str,
        request: Request,
        notify: Notify,
    ) {
        self.stop();
        let job = Job {
            source,
            key: Key::new(connection, &request.project),
            cache: self.cache.clone(),
            slot: self.slot.clone(),
            request,
            notify,
        };
        self.job = Some(tokio::spawn(job.run()));
    }

    pub(super) fn stop(&mut self) {
        if let Some(job) = self.job.take() {
            job.abort();
        }
    }
}

struct Job {
    source: Arc<dyn Source>,
    key: Key,
    cache: Cache,
    slot: Arc<Semaphore>,
    request: Request,
    notify: Notify,
}

impl Job {
    async fn run(self) {
        let made = tokio::time::timeout(TIMEOUT, self.make()).await;
        let made = made.unwrap_or_else(|_| {
            Err(SourceError::new(
                "SERVER_UNREACHABLE",
                "The server did not answer in time",
            ))
        });
        let cover = made
            .inspect_err(|error| eprintln!("cover of {}: {error}", self.request.project))
            .ok();
        self.send(cover, true);
    }

    fn send(&self, cover: Option<Cover>, last: bool) {
        (self.notify)(Message::Cover {
            project: self.request.project.clone(),
            cover,
            last,
        });
    }

    async fn make(&self) -> Result<Cover, SourceError> {
        let (cache, key) = (self.cache.clone(), self.key.clone());
        if let Some(cover) = self.step(move || cache.read(&key)).await? {
            if cover.revision == self.request.revision {
                return Ok(cover);
            }
            if self.request.shown != Some(cover.revision) {
                self.send(Some(cover), false);
            }
        }
        let cover = self.draw().await?;
        let (cache, key) = (self.cache.clone(), self.key.clone());
        self.step(move || {
            if let Err(error) = cache.write(&key, &cover) {
                eprintln!("covers: {error}");
            }
            cover
        })
        .await
    }

    async fn draw(&self) -> Result<Cover, SourceError> {
        let project = &self.request.project;
        let SnapshotRead::Snapshot { json, .. } = self.source.snapshot(project, None).await? else {
            return Err(SourceError::new("INVALID_RESPONSE", "No snapshot was sent"));
        };
        let mut sketch = match self.step(move || Sketch::start(&json)).await?? {
            Start::Done(cover) => return Ok(cover),
            Start::Sketch(sketch) => sketch,
        };
        loop {
            let step;
            (sketch, step) = self
                .step(move || {
                    let step = sketch.advance();
                    (sketch, step)
                })
                .await?;
            let wanted = match step {
                Step::Ready => break,
                Step::TooSlow => return Ok(sketch.skip()),
                Step::Fetch(wanted) => wanted,
            };
            for (resource, media) in wanted {
                let bytes = match resource.kind {
                    ResourceKind::Font => self.source.font(project, &resource.id).await,
                    ResourceKind::Image => self.source.asset(project, &resource.id).await,
                };
                let bytes = match bytes {
                    // Not drawn without it: the cover would be kept for this revision.
                    Err(error) if error.is_temporary() => return Err(error),
                    bytes => bytes.ok(),
                };
                sketch = self
                    .step(move || {
                        match resource.kind {
                            ResourceKind::Font => sketch.font(resource, bytes.as_deref()),
                            ResourceKind::Image => {
                                let image = bytes
                                    .zip(media)
                                    .and_then(|(b, media)| decode(&b, &resource.hash, &media));
                                sketch.image(resource, image);
                            }
                        }
                        sketch
                    })
                    .await?;
            }
        }
        self.step(move || sketch.finish()).await
    }

    /// Runs `work` on a blocking thread, one step of any job at a time.
    async fn step<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, SourceError> {
        let stopped = || SourceError::new("INTERNAL_ERROR", "The cover could not be drawn");
        let slot = self.slot.clone().acquire_owned().await;
        let slot = slot.map_err(|_| stopped())?;
        spawn_blocking(move || {
            let _slot = slot;
            work()
        })
        .await
        .map_err(|_| stopped())
    }
}
