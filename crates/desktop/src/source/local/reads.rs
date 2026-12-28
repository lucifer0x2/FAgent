//! The reads that can load a project into node memory. Whoever unloads it waits for those on
//! their way: one that ended afterwards would load it again, with nobody left to look at it.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};

/// Shared by every source of one storage: a source that was replaced may still be reading.
#[derive(Clone, Default)]
pub struct Reads {
    /// Only projects that are being read or unloaded.
    projects: Arc<Mutex<HashMap<String, Arc<RwLock<()>>>>>,
}

impl Reads {
    /// Hold it until the read is over. Waits for an unload that came first.
    pub async fn enter(&self, project: &str) -> OwnedRwLockReadGuard<()> {
        self.lock(project).read_owned().await
    }

    /// Waits for every read of `project`; later ones wait until this is dropped.
    pub async fn end(&self, project: &str) -> OwnedRwLockWriteGuard<()> {
        self.lock(project).write_owned().await
    }

    fn lock(&self, project: &str) -> Arc<RwLock<()>> {
        let mut projects = self.projects.lock().expect("reads lock");
        // The guards and those who wait for one share it.
        projects.retain(|_, lock| Arc::strong_count(lock) > 1);
        projects.entry(project.to_owned()).or_default().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;

    #[tokio::test]
    async fn an_end_waits_for_the_reads_before_it_and_holds_up_those_after_it() {
        let reads = Reads::default();
        let first = reads.enter("p").await;
        let second = reads
            .clone()
            .enter("p")
            .now_or_never()
            .expect("reads share");
        let mut end = std::pin::pin!(reads.end("p"));
        assert!(end.as_mut().now_or_never().is_none());
        assert!(reads.enter("p").now_or_never().is_none(), "it is in line");
        assert!(reads.enter("other").now_or_never().is_some());
        drop((first, second));
        let end = end.await;
        assert!(reads.enter("p").now_or_never().is_none());
        drop(end);
        reads.enter("p").await;
        reads.enter("other").await;
        assert_eq!(reads.projects.lock().unwrap().len(), 1, "no list of all");
    }

    #[tokio::test]
    async fn an_end_that_is_given_up_holds_up_nobody() {
        let reads = Reads::default();
        let reading = reads.enter("p").await;
        assert!(reads.end("p").now_or_never().is_none());
        assert!(reads.enter("p").now_or_never().is_some());
        drop(reading);
    }
}
