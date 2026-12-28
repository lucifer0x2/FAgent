//! Files replaced atomically: the app's own, readable by the user only, and exports.
use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};
use tempfile::Builder;

/// `Ok(None)` when the file does not exist; an unreadable or invalid file is an error.
pub fn read<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let bytes = read_bytes(path)?;
    Ok(bytes
        .map(|bytes| serde_json::from_slice(&bytes))
        .transpose()?)
}

pub fn read_bytes(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn write<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    write_bytes(path, &serde_json::to_vec_pretty(value)?)
}

pub fn write_bytes(path: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(folder(path)?)?;
    replace(path, bytes, &mut Builder::new(), false)
}

/// [`write_bytes`] for a file the app does not start without: the contents are on the disk before
/// they take the old file's place, so that a power failure leaves one of the two.
pub fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(folder(path)?)?;
    replace(path, bytes, &mut Builder::new(), true)
}

/// Replaces a file the user chose. It gets the permissions of any file they save.
pub fn export(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut staged = Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Less what the user's umask takes away.
        staged.permissions(fs::Permissions::from_mode(0o666));
    }
    replace(path, bytes, &mut staged, false)
}

/// Replaces `path` in one step, so a failure leaves neither half a file nor a lost one. The
/// new file is `tempfile`'s: created under a name nothing has, readable by the user only from
/// the start unless `staged` says otherwise, and removed when it does not get its place.
fn replace(
    path: &Path,
    bytes: &[u8],
    staged: &mut Builder<'_, '_>,
    synced: bool,
) -> io::Result<()> {
    let staged = staged.prefix(".fagent-").suffix(".part");
    let mut file = staged.tempfile_in(folder(path)?)?;
    file.write_all(bytes)?;
    if synced {
        file.as_file().sync_all()?;
    }
    file.persist(path)?;
    Ok(())
}

fn folder(path: &Path) -> io::Result<&Path> {
    path.file_name()
        .and(path.parent())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Not a file path"))
}

#[cfg(test)]
mod tests {
    use super::*;

    type Write = fn(&Path, &[u8]) -> io::Result<()>;
    const WRITERS: [Write; 3] = [write_bytes, write_synced, export];

    #[test]
    fn a_file_is_replaced_whole_and_its_neighbors_stay() {
        for write in WRITERS {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("Card.png");
            // Names this app once staged under: somebody else's files now.
            let staged = format!(".Card.png.{}.part", std::process::id());
            let theirs = ["Card.png.tmp", &staged].map(|name| dir.path().join(name));
            for file in &theirs {
                fs::write(file, "theirs").unwrap();
            }
            write(&path, b"first").unwrap();
            write(&path, b"second").unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"second");
            for file in &theirs {
                assert_eq!(fs::read(file).unwrap(), b"theirs");
            }
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
            // A directory in the way: the rename fails and leaves nothing behind.
            let taken = dir.path().join("taken.png");
            fs::create_dir_all(taken.join("kept")).unwrap();
            assert!(write(&taken, b"third").is_err());
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 4);
            assert!(write(Path::new("/"), b"none").is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed_and_only_an_export_is_for_others() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let mode = |path: &Path| fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777;
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        fs::write(&outside, "outside").unwrap();
        for (write, expected) in WRITERS.into_iter().zip([0o600, 0o600, mode(&outside)]) {
            let dir = tempfile::tempdir().unwrap();
            let link = dir.path().join("Card.png.tmp");
            symlink(&outside, &link).unwrap();
            // A link in the file's own place is replaced, not written through.
            let path = dir.path().join("Card.png");
            symlink(&outside, &path).unwrap();
            write(&path, b"mine").unwrap();
            assert_eq!(fs::read(&outside).unwrap(), b"outside");
            assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
            assert_eq!(fs::read(&path).unwrap(), b"mine");
            assert_eq!(mode(&path), expected);
        }
    }
}
