//! Saving an exported node: the source computes the file, this writes it where the user chose.
use super::{Message, Notify};
use crate::source::{Export, Source};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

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
    tokio::task::spawn_blocking(move || match write(&path, &bytes) {
        Ok(()) => Ok(path),
        Err(error) => Err(format!("The file could not be written: {error}")),
    })
    .await
    .map_err(|_| "The file could not be written".to_owned())?
}

/// Replaces `path` in one step, so a failure leaves neither half a file nor a lost one.
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "No file name"))?;
    let mut staged = std::ffi::OsString::from(".");
    staged.push(name);
    staged.push(format!(".{}.part", std::process::id()));
    let staged = path.with_file_name(staged);
    fs::write(&staged, bytes)
        .and_then(|()| fs::rename(&staged, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&staged);
        })
}

#[cfg(test)]
mod tests {
    use super::write;
    use std::fs;

    #[test]
    fn a_file_is_replaced_whole_and_a_failure_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Card.png");
        write(&path, b"first").unwrap();
        write(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        // A directory in the way: the rename fails, and so must the staged file go.
        let taken = dir.path().join("taken.png");
        fs::create_dir(&taken).unwrap();
        fs::write(taken.join("kept"), b"x").unwrap();
        assert!(write(&taken, b"third").is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
