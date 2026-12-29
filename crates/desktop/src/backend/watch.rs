//! One open project: its snapshot now, and again after every change.
use super::{Message, Notify};
use crate::{
    board::Document,
    source::{Change, Design, Finding, SnapshotRead, Source, SourceError},
};
use futures_util::{FutureExt, StreamExt};
use serde::Deserialize;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::task::JoinHandle;

const FIRST_RETRY: Duration = Duration::from_secs(2);
const LAST_RETRY: Duration = Duration::from_secs(30);

/// How current a tab is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Live {
    On,
    /// The connection was lost; it is being retried.
    Reconnecting,
    /// The server sends no live updates: the user reloads for the latest revision.
    Off,
    /// The snapshot could not be read; it is being retried.
    Failed(SourceError),
    /// The project is gone, or no longer visible here. Not retried.
    Lost(SourceError),
}

/// What the tab holds already.
#[derive(Default)]
struct Cursor {
    revision: Option<u64>,
    etag: Option<String>,
    finding: Option<Finding>,
}

/// Follows one project on whatever source is current, from the revision it last loaded.
#[derive(Default)]
pub(super) struct Watch {
    cursor: Arc<Mutex<Cursor>>,
    task: Option<JoinHandle<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

impl Watch {
    /// (Re)starts on `source`. The snapshot is read again with the validator of the last one,
    /// so nothing is sent when nothing changed.
    pub(super) fn follow(&mut self, project: &str, source: Arc<dyn Source>, notify: Notify) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        let follower = Follower {
            project: project.to_owned(),
            source,
            notify,
            cursor: self.cursor.clone(),
        };
        self.task = Some(tokio::spawn(follower.run()));
    }
}

struct Follower {
    project: String,
    source: Arc<dyn Source>,
    notify: Notify,
    cursor: Arc<Mutex<Cursor>>,
}

/// The project cannot be read here any more.
struct Lost;

impl Follower {
    async fn run(self) {
        futures_util::join!(self.follow(), self.listen());
    }

    /// Tells what is wrong with the project, once: a new source says it again.
    async fn listen(&self) {
        let mut findings = self.source.findings(&self.project);
        while let Some(finding) = findings.next().await {
            let told = {
                let mut cursor = self.cursor.lock().expect("cursor lock");
                cursor.finding.replace(finding.clone())
            };
            if told.as_ref() != Some(&finding) {
                (self.notify)(Message::Found {
                    project: self.project.clone(),
                    finding,
                });
            }
        }
    }

    async fn follow(&self) {
        if self.load().await.is_err() {
            return;
        }
        let from = self.revision().unwrap_or_default();
        let mut changes = self.source.follow(&self.project, from);
        self.live(Live::On);
        // The stream ends when the host replaces the source and calls `follow` again.
        while let Some(change) = changes.next().await {
            let mut latest = Some(change);
            let mut moved = None;
            // An agent commits faster than a large snapshot loads: only the last one matters.
            while let Some(change) = latest {
                match change {
                    Change::Revision(revision) => moved = Some(revision),
                    Change::Connected => self.live(Live::On),
                    Change::Reconnecting => self.live(Live::Reconnecting),
                    Change::LiveDisabled => return self.live(Live::Off),
                    Change::Gone(error) => return self.live(Live::Lost(error)),
                }
                latest = changes.next().now_or_never().flatten();
            }
            if moved.is_some() && moved != self.revision() && self.load().await.is_err() {
                return;
            }
        }
    }

    fn live(&self, live: Live) {
        (self.notify)(Message::Live {
            project: self.project.clone(),
            live,
        });
    }

    fn revision(&self) -> Option<u64> {
        self.cursor.lock().expect("cursor lock").revision
    }

    /// Reads and sends the latest snapshot, retrying while the server cannot be reached.
    async fn load(&self) -> Result<(), Lost> {
        let mut retry = FIRST_RETRY;
        loop {
            let etag = self.cursor.lock().expect("cursor lock").etag.clone();
            let error = match self.read(etag.as_deref()).await {
                Ok(()) => {
                    if retry != FIRST_RETRY {
                        self.live(Live::On);
                    }
                    return Ok(());
                }
                Err(error) => error,
            };
            if !error.is_temporary() {
                self.live(Live::Lost(error));
                return Err(Lost);
            }
            self.live(Live::Failed(error));
            tokio::time::sleep(retry).await;
            retry = (retry * 2).min(LAST_RETRY);
        }
    }

    async fn read(&self, etag: Option<&str>) -> Result<(), SourceError> {
        let SnapshotRead::Snapshot { design, etag } =
            self.source.snapshot(&self.project, etag).await?
        else {
            return Ok(());
        };
        let project = self.project.clone();
        let read = tokio::task::spawn_blocking(move || read(project, design)).await;
        let failed = |_| SourceError::new("INVALID_RESPONSE", "The project could not be read");
        let (revision, message) = read.map_err(failed)??;
        // Sent before the cursor moves: an abort in between cannot lose a revision.
        (self.notify)(message);
        let mut cursor = self.cursor.lock().expect("cursor lock");
        cursor.revision = Some(revision);
        cursor.etag = (!etag.is_empty()).then_some(etag);
        Ok(())
    }
}

/// The revision of `design` and what to say about it. An error means that it is no project.
pub(super) fn read(project: String, design: Design) -> Result<(u64, Message), SourceError> {
    #[derive(Deserialize)]
    struct Header {
        revision: u64,
    }
    let header = match &design {
        Design::Json(json) => serde_json::from_str::<Header>(json).ok(),
        Design::Shared(_) => None,
    };
    match (Document::read(design), header) {
        (Ok(document), _) => {
            let document = Arc::new(document);
            Ok((document.revision, Message::Snapshot { project, document }))
        }
        (Err(error), Some(Header { revision })) => {
            let error = error.message;
            Ok((revision, Message::Unreadable { project, error }))
        }
        (Err(error), None) => Err(SourceError::new("INVALID_RESPONSE", error.message)),
    }
}
