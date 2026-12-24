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
        let result = save(source, &export, path).await;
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
