//! Saving an exported node: the source computes the file, this writes it where the user chose.
use super::{Message, Notify};
use crate::{
    files,
    source::{Export, Source, SourceError},
};
use std::{path::PathBuf, sync::Arc};

/// Closing the tab or changing the connection does not end it, so it always answers with
/// [`Message::Exported`]. A replaced local source fails or finishes its job soon.
pub(super) async fn run(
    source: Option<Arc<dyn Source>>,
    export: Export,
    path: PathBuf,
    notify: Notify,
) {
    // On a task of its own: if a source panics, that is an answer too.
    let asked = export.clone();
    let saving = tokio::spawn(async move { save(source, asked, path).await });
    let result = saving
        .await
        .unwrap_or_else(|_| Err("The export stopped unexpectedly".into()));
    notify(Message::Exported { export, result });
}

async fn save(
    source: Option<Arc<dyn Source>>,
    mut export: Export,
    path: PathBuf,
) -> Result<PathBuf, String> {
    let source = source.ok_or("Nothing is connected")?;
    let mut answer = source.export(&export).await;
    if is_outdated(&answer) {
        // A commit was faster. Only the latest revision can be exported.
        if let Some(latest) = latest(&*source, &export.project).await {
            export.revision = latest;
            answer = source.export(&export).await;
        }
    }
    if is_outdated(&answer) {
        return Err("The project keeps changing. Try again in a moment".into());
    }
    let bytes = answer.map_err(|error| error.message)?;
    drop(source);
    tokio::task::spawn_blocking(move || match files::export(&path, &bytes) {
        Ok(()) => Ok(path),
        Err(error) => Err(format!("The file could not be written: {error}")),
    })
    .await
    .map_err(|_| "The file could not be written".to_owned())?
}

fn is_outdated(answer: &Result<Vec<u8>, SourceError>) -> bool {
    matches!(answer, Err(error) if error.code == "REVISION_UNAVAILABLE")
}

async fn latest(source: &dyn Source, project: &str) -> Option<u64> {
    let projects = source.projects().await.ok()?;
    let project = projects
        .iter()
        .find(|listed| listed.project_id == project)?;
    Some(project.revision)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{Change, ExportFormat, ProjectRef, Result, SnapshotRead};
    use futures_util::{future::BoxFuture, stream::BoxStream};
    use std::{
        path::Path,
        sync::atomic::{AtomicU64, Ordering},
    };
    use tokio::sync::mpsc;

    /// Agents commit once whenever it is asked for a file, as often as `commits`.
    struct Moving {
        revision: AtomicU64,
        commits: AtomicU64,
    }

    impl Source for Moving {
        fn projects(&self) -> BoxFuture<'_, Result<Vec<ProjectRef>>> {
            let project = ProjectRef {
                project_id: "p".into(),
                slug: "p".into(),
                name: "P".into(),
                revision: self.revision.load(Ordering::Relaxed),
            };
            Box::pin(async { Ok(vec![project]) })
        }
        fn snapshot<'a>(
            &'a self,
            _: &'a str,
            _: Option<&'a str>,
        ) -> BoxFuture<'a, Result<SnapshotRead>> {
            unreachable!()
        }
        fn font<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
            unreachable!()
        }
        fn asset<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
            unreachable!()
        }
        fn export<'a>(&'a self, export: &'a Export) -> BoxFuture<'a, Result<Vec<u8>>> {
            assert_ne!(export.node, "broken", "an export that breaks");
            if self.commits.load(Ordering::Relaxed) > 0 {
                self.commits.fetch_sub(1, Ordering::Relaxed);
                self.revision.fetch_add(1, Ordering::Relaxed);
            }
            let latest = self.revision.load(Ordering::Relaxed);
            let answer = match export.revision == latest {
                true => Ok(latest.to_string().into_bytes()),
                false => {
                    let message = "omit revision or pass the latest";
                    Err(SourceError::new("REVISION_UNAVAILABLE", message))
                }
            };
            Box::pin(async { answer })
        }
        fn follow(&self, _: &str, _: u64) -> BoxStream<'static, Change> {
            unreachable!()
        }
        fn workspace(&self) -> BoxStream<'static, ()> {
            unreachable!()
        }
    }

    /// What the window hears about an export of revision 1.
    async fn answered(
        node: &str,
        commits: u64,
        path: &Path,
    ) -> std::result::Result<PathBuf, String> {
        let (sender, mut answers) = mpsc::unbounded_channel();
        let notify: Notify = Arc::new(move |message| {
            let _ = sender.send(message);
        });
        let export = Export {
            project: "p".into(),
            node: node.into(),
            revision: 1,
            format: ExportFormat::Png,
            file_name: "Card.png".into(),
        };
        let source = Moving {
            revision: 1.into(),
            commits: commits.into(),
        };
        run(Some(Arc::new(source)), export.clone(), path.into(), notify).await;
        let Some(Message::Exported {
            export: answered,
            result,
        }) = answers.recv().await
        else {
            panic!("expected an answer")
        };
        assert_eq!(answered, export);
        result
    }

    /// The window lets one export run at a time and waits for this answer.
    #[tokio::test]
    async fn an_export_that_breaks_is_answered_too() {
        let message = answered("broken", 0, Path::new("never-written.png")).await;
        assert!(!message.unwrap_err().is_empty());
    }

    #[tokio::test]
    async fn an_export_that_a_commit_overtook_is_of_the_new_revision() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Card.png");
        for (commits, shown) in [(0, "1"), (1, "2")] {
            assert_eq!(answered("card", commits, &path).await, Ok(path.clone()));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), shown);
        }
        // Once more is enough; and the server's words are for an agent.
        let message = answered("card", 2, &path).await.unwrap_err();
        assert!(!message.contains("omit"), "{message}");
    }
}
