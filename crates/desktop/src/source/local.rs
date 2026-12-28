//! The in-process source: no HTTP, no SSE, no second copy of the design in storage.
use super::{Change, Export, ProjectRef, Result, SnapshotRead, Source, SourceError};
use fagent_server::{
    embed::{self, LocalViewer, ProjectChange},
    AppState,
};
use futures_util::{future::BoxFuture, stream::BoxStream, FutureExt, StreamExt};
use std::time::Duration;

/// Before a project is followed again after the database could not answer.
const RETRY: Duration = Duration::from_secs(1);

pub struct LocalSource {
    viewer: LocalViewer,
}

impl LocalSource {
    /// Reads through `state`; a host that replaces its `AppState` builds a new source.
    pub fn new(state: AppState) -> Self {
        Self {
            viewer: LocalViewer::new(state),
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
            Ok(match self.viewer.snapshot(project, etag).await? {
                embed::SnapshotRead::Unchanged => SnapshotRead::Unchanged,
                embed::SnapshotRead::Snapshot { json, etag } => SnapshotRead::Snapshot {
                    json: String::from_utf8(json.into())
                        .map_err(|_| SourceError::new("INVALID_RESPONSE", "Invalid snapshot"))?,
                    etag,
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

    fn workspace(&self) -> BoxStream<'static, ()> {
        self.viewer.workspace().boxed()
    }
}
