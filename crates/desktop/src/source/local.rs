//! The in-process source: no HTTP, no SSE, no second copy of the design in storage.
use super::{
    Change, Design, Export, Finding, ProjectRef, Result, SnapshotRead, Source, SourceError,
};
use fagent_server::{
    embed::{LocalViewer, ProjectChange, ResidentMemory, ViewRead},
    AppState,
};
use futures_util::{future::BoxFuture, stream::BoxStream, FutureExt, StreamExt};
use std::time::Duration;

mod findings;
mod reads;
pub use findings::Findings;
pub use reads::Reads;

/// Before a project is followed again after the database could not answer.
const RETRY: Duration = Duration::from_secs(1);

pub struct LocalSource {
    viewer: LocalViewer,
    reads: Reads,
    findings: Findings,
}

impl LocalSource {
    /// Reads through `state`; a host that replaces its `AppState` builds a new source, with the
    /// same `reads` and `findings` while the storage is the same.
    pub fn new(state: AppState, reads: Reads, findings: Findings) -> Self {
        Self {
            viewer: LocalViewer::new(state),
            reads,
            findings,
        }
    }
}

impl Source for LocalSource {
    fn projects(&self) -> BoxFuture<'_, Result<Vec<ProjectRef>>> {
        async {
            let projects = self.viewer.projects().await?;
            Ok(projects
                .into_iter()
                .map(|meta| ProjectRef {
                    project_id: meta.project_id,
                    slug: meta.slug,
                    name: meta.name,
                    revision: meta.revision,
                })
                .collect())
        }
        .boxed()
    }

    fn snapshot<'a>(
        &'a self,
        project: &'a str,
        etag: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SnapshotRead>> {
        async move {
            let reading = self.reads.enter(project).await;
            let viewer = self.viewer.clone();
            let (project, etag) = (project.to_owned(), etag.map(str::to_owned));
            // On a task of its own: the read goes on when its reader is stopped, and only the
            // end of it may let an unload through.
            let read = tokio::spawn(async move {
                let read = viewer.view(&project, etag.as_deref()).await;
                drop(reading);
                read
            });
            let stopped = |_| SourceError::new("INTERNAL_ERROR", "The project could not be read");
            Ok(match read.await.map_err(stopped)?? {
                ViewRead::Unchanged => SnapshotRead::Unchanged,
                ViewRead::View { view, version } => SnapshotRead::Snapshot {
                    design: Design::Shared(view),
                    etag: version,
                },
            })
        }
        .boxed()
    }

    fn font<'a>(&'a self, project: &'a str, font: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        async move { Ok(self.viewer.font(project, font).await?) }.boxed()
    }

    fn asset<'a>(&'a self, project: &'a str, asset: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        async move { Ok(self.viewer.asset(project, asset).await?.1) }.boxed()
    }

    fn export<'a>(&'a self, export: &'a Export) -> BoxFuture<'a, Result<Vec<u8>>> {
        async move {
            // Nothing stops an export.
            let _reading = self.reads.enter(&export.project).await;
            let format = export.format.extension();
            let bytes = self
                .viewer
                .export(&export.project, &export.node, export.revision, format)
                .await?;
            Ok(bytes.into())
        }
        .boxed()
    }

    fn follow(&self, project: &str, revision: u64) -> BoxStream<'static, Change> {
        let viewer = self.viewer.clone();
        let project = project.to_owned();
        async_stream::stream! {
            let mut from = revision;
            let mut lost = false;
            loop {
                let changes = match viewer.follow(&project, from).await {
                    Ok(changes) => changes,
                    Err(error) => {
                        let error = SourceError::from(error);
                        if !error.is_temporary() {
                            yield Change::Gone(error);
                            return;
                        }
                        lost = true;
                        yield Change::Reconnecting;
                        tokio::time::sleep(RETRY).await;
                        continue;
                    }
                };
                if std::mem::take(&mut lost) {
                    yield Change::Connected;
                }
                let before = from;
                let mut changes = std::pin::pin!(changes);
                let mut reset = false;
                while let Some(change) = changes.next().await {
                    let (ProjectChange::Commit { revision } | ProjectChange::Reset { revision }) =
                        change;
                    reset = matches!(change, ProjectChange::Reset { .. });
                    from = revision;
                    yield Change::Revision(revision);
                }
                // Anything but a reset ends with the `AppState`: the host replaces this source.
                if !reset {
                    return;
                }
                // The log could not be read: the next answer would be the same.
                if from == before {
                    tokio::time::sleep(RETRY).await;
                }
            }
        }
        .boxed()
    }

    fn findings(&self, project: &str) -> BoxStream<'static, Finding> {
        self.findings
            .follow(self.viewer.clone(), project.to_owned())
    }

    fn workspace(&self) -> BoxStream<'static, ()> {
        self.viewer.workspace().boxed()
    }

    fn memory(&self) -> Option<ResidentMemory> {
        Some(self.viewer.resident_memory())
    }

    fn unload<'a>(&'a self, project: &'a str) -> BoxFuture<'a, ()> {
        async move {
            let alone = self.reads.end(project).await;
            let (viewer, project) = (self.viewer.clone(), project.to_owned());
            // It frees the project, which takes a moment. Whoever stops waiting for it stops
            // nothing: the next read still waits for `alone`.
            let unload = tokio::task::spawn_blocking(move || {
                viewer.unload_project(&project);
                drop(alone);
            });
            if let Err(error) = unload.await {
                eprintln!("unload: {error}");
            }
        }
        .boxed()
    }
}
