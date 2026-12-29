//! What the validation of loaded projects finds, for whoever shows one of them.
use crate::source::Finding;
use fagent_server::embed::LocalViewer;
use fagent_storage::Storage;
use futures_util::{stream::BoxStream, StreamExt};
use tokio::sync::watch;

/// Shared by every source of one storage, as the storage tells one listener.
#[derive(Clone)]
pub struct Findings {
    /// Something was found: each follower looks whether it is about its project.
    found: watch::Receiver<()>,
}

impl Findings {
    /// Takes the place of whoever listened to `storage` before.
    pub fn of(storage: &Storage) -> Self {
        let (tell, found) = watch::channel(());
        storage.on_finding(move |_| {
            let _ = tell.send(());
        });
        Self { found }
    }

    /// What is known of `project` now, and what is found later. Ends with the storage.
    pub(super) fn follow(
        &self,
        viewer: LocalViewer,
        project: String,
    ) -> BoxStream<'static, Finding> {
        let mut found = self.found.clone();
        async_stream::stream! {
            let mut told = None;
            loop {
                found.mark_unchanged();
                let now = viewer.finding(&project).map(Finding::from);
                if now != told {
                    told.clone_from(&now);
                    if let Some(finding) = now {
                        yield finding;
                    }
                }
                if found.changed().await.is_err() {
                    return;
                }
            }
        }
        .boxed()
    }
}
