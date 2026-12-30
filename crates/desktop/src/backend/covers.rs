//! Makes one library cover at a time: from the disk cache, else from the project's snapshot.
//! The source is only held between the steps, never on a blocking thread, so a stopped job
//! does not keep a database open.
use super::{decode, Message, Notify};
use crate::{
    board::ResourceKind,
    covers::{
        cache::{Cache, Key},
        picture::{Sketch, Start, Step, MAX_COMPUTE},
        Cover, Request,
    },
    source::{SnapshotRead, Source, SourceError},
};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, OnceLock},
    time::Duration,
};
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
    /// The projects the user unloaded, with the revision each left RAM at once that is known. The
    /// window can only guess it, from a list that may be older.
    left: HashMap<String, Arc<OnceLock<u64>>>,
    /// [`MAX_COMPUTE`], shorter in tests.
    max_compute: Duration,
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
            left: HashMap::new(),
            max_compute: MAX_COMPUTE,
        }
    }

    /// Stops the current cover and makes `request`'s. Always answers with a last
    /// [`Message::Cover`] unless it is stopped.
    pub(super) fn make(
        &mut self,
        source: Arc<dyn Source>,
        connection: &str,
        mut request: Request,
        notify: Notify,
    ) {
        self.stop();
        if let Some(left) = self.left.get(&request.project) {
            request.kept_only |= left.get().is_none_or(|at| request.revision <= *at);
        }
        let job = Job {
            source,
            key: Key::new(connection, &request.project),
            cache: self.cache.clone(),
            slot: self.slot.clone(),
            max_compute: self.max_compute,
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

    /// The user unloads `project`: until it is opened, only a commit from after it has left makes
    /// a cover that loads it. The caller sets the revision it left at.
    pub(super) fn unloaded(&mut self, project: &str) -> Arc<OnceLock<u64>> {
        let left = Arc::default();
        self.left.insert(project.to_owned(), Arc::clone(&left));
        left
    }

    pub(super) fn opened(&mut self, project: &str) {
        self.left.remove(project);
    }

    /// Another database or server: nothing here belongs to it.
    pub(super) fn clear(&mut self) {
        self.stop();
        self.left.clear();
    }
}

struct Job {
    source: Arc<dyn Source>,
    key: Key,
    cache: Cache,
    slot: Arc<Semaphore>,
    max_compute: Duration,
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
            .unwrap_or_default();
        self.send(cover, true);
    }

    fn send(&self, cover: Option<Cover>, last: bool) {
        (self.notify)(Message::Cover {
            project: self.request.project.clone(),
            cover,
            last,
        });
    }

    /// `None` when there is no cover on disk and none may be drawn.
    async fn make(&self) -> Result<Option<Cover>, SourceError> {
        let (cache, key) = (self.cache.clone(), self.key.clone());
        let kept = self.step(move || cache.read(&key)).await?;
        if self.request.kept_only {
            return Ok(kept);
        }
        if let Some(cover) = kept {
            if cover.revision == self.request.revision {
                return Ok(Some(cover));
            }
            if self.request.shown != Some(cover.revision) {
                self.send(Some(cover), false);
            }
        }
        let (cover, lasting) = self.draw().await?;
        if !lasting {
            return Ok(Some(cover));
        }
        let (cache, key) = (self.cache.clone(), self.key.clone());
        self.step(move || {
            if let Err(error) = cache.write(&key, &cover) {
                eprintln!("covers: {error}");
            }
            Some(cover)
        })
        .await
    }

    /// The cover, and whether the revision always has this one: not when it lacks a font or image
    /// that could not be read, or when it took too long. On disk such a cover would stay until the
    /// next commit, also after what was missing is back or the machine is no longer busy.
    async fn draw(&self) -> Result<(Cover, bool), SourceError> {
        let project = &self.request.project;
        let SnapshotRead::Snapshot { design, .. } = self.source.snapshot(project, None).await?
        else {
            return Err(SourceError::new("INVALID_RESPONSE", "No snapshot was sent"));
        };
        let max_compute = self.max_compute;
        let start = self.step(move || Sketch::start(design, max_compute));
        let mut sketch = match start.await?? {
            Start::Done(cover) => return Ok((cover, true)),
            Start::Sketch(sketch) => sketch,
        };
        let mut complete = true;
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
                Step::TooSlow => return Ok((sketch.skip(), false)),
                Step::Fetch(wanted) => wanted,
            };
            for (resource, media) in wanted {
                let bytes = match resource.kind {
                    ResourceKind::Font => self.source.font(project, &resource.id).await,
                    ResourceKind::Image => self.source.asset(project, resource.source()).await,
                };
                let bytes = match bytes {
                    // Asked for again soon, and not drawn without it until then.
                    Err(error) if error.is_temporary() => return Err(error),
                    bytes => bytes.ok(),
                };
                complete &= bytes.is_some();
                sketch = self
                    .step(move || {
                        match resource.kind {
                            ResourceKind::Font => sketch.font(resource, bytes.as_deref()),
                            ResourceKind::Image => {
                                let image = bytes
                                    .zip(media)
                                    .and_then(|(b, media)| decode(&b, &resource, &media));
                                sketch.image(resource, image);
                            }
                        }
                        sketch
                    })
                    .await?;
            }
        }
        let cover = self.step(move || sketch.finish()).await?;
        Ok((cover, complete))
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

#[cfg(test)]
mod tests;
