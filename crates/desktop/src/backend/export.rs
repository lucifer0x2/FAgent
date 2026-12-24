//! Saving an exported node: the source computes the file, this writes it where the user chose.
use super::{Message, Notify};
use crate::{
    files,
    source::{Export, Source},
};
use std::{path::PathBuf, sync::Arc};

/// Runs on its own: closing the tab or changing the connection does not end it, so it always
/// answers with [`Message::Exported`]. A replaced local source fails or finishes its job soon.
pub(super) fn start(
    source: Option<Arc<dyn Source>>,
    export: Export,
    path: PathBuf,
    notify: Notify,
) {
    tokio::spawn(async move {
        // On a task of its own: if a source panics, that is an answer too.
        let asked = export.clone();
        let saving = tokio::spawn(async move { save(source, &asked, path).await });
        let result = saving
            .await
            .unwrap_or_else(|_| Err("The export stopped unexpectedly".into()));
        notify(Message::Exported { export, result });
    });
}

async fn save(
    source: Option<Arc<dyn Source>>,
    export: &Export,
    path: PathBuf,
) -> Result<PathBuf, String> {
    let source = source.ok_or("Nothing is connected")?;
    let bytes = source.export(export).await.map_err(|error| error.message)?;
    drop(source);
    tokio::task::spawn_blocking(move || match files::export(&path, &bytes) {
        Ok(()) => Ok(path),
        Err(error) => Err(format!("The file could not be written: {error}")),
    })
    .await
    .map_err(|_| "The file could not be written".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{Change, ExportFormat, ProjectRef, Result, SnapshotRead};
    use futures_util::{future::BoxFuture, stream::BoxStream};
    use tokio::sync::mpsc;

    struct Broken;

    impl Source for Broken {
        fn projects(&self) -> BoxFuture<'_, Result<Vec<ProjectRef>>> {
            unreachable!()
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
        fn export<'a>(&'a self, _: &'a Export) -> BoxFuture<'a, Result<Vec<u8>>> {
            Box::pin(async { panic!("an export that breaks") })
        }
        fn follow(&self, _: &str, _: u64) -> BoxStream<'static, Change> {
            unreachable!()
        }
        fn workspace(&self) -> BoxStream<'static, ()> {
            unreachable!()
        }
    }

    /// The window lets one export run at a time and waits for this answer.
    #[tokio::test]
    async fn an_export_that_breaks_is_answered_too() {
        let (sender, mut answers) = mpsc::unbounded_channel();
        let notify: Notify = Arc::new(move |message| {
            let _ = sender.send(message);
        });
        let export = Export {
            project: "p".into(),
            node: "frame".into(),
            revision: 1,
            format: ExportFormat::Png,
            file_name: "Card.png".into(),
        };
        let path = PathBuf::from("never-written.png");
        start(Some(Arc::new(Broken)), export.clone(), path, notify);
        let Some(Message::Exported {
            export: answered,
            result: Err(message),
        }) = answers.recv().await
        else {
            panic!("expected a failed export")
        };
        assert_eq!(answered, export);
        assert!(!message.is_empty());
    }
}
