//! Read-only inspection of a SQLite data root for a settings screen: it never creates the root,
//! the lock file or a project database, and opens no SQLite connection (a read-only WAL open
//! may still create `-wal`/`-shm` files). The only side effect is a shared lock on an existing
//! `.instance.lock`, taken and released at once to learn whether another backend owns the root.
use crate::*;

/// The lock file `Store::open` creates and holds exclusively for its lifetime.
pub(crate) const LOCK_FILE: &str = ".instance.lock";

/// What `Store::open` would find at a data root, observed without opening it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RootProbe {
    /// Nothing exists at the path; opening the root creates it.
    Missing,
    /// No backend holds the root. `projects` counts project directories (a valid slug holding a
    /// `db.sql` file), the same entries `list_projects` reads.
    Available { projects: usize },
    /// Another backend holds the root's lock; opening it fails with `DATA_ROOT_LOCKED`.
    Locked,
}

/// Inspects `data_root` without writing. A path that exists but is not a directory, or a lock
/// file that is a symlink, fails with `PATH_REJECTED`, as `Store::open` would.
///
/// While the shared lock is held, a `Store::open` of the same root in another process (its
/// `try_lock_exclusive`) fails with `DATA_ROOT_LOCKED`. The window is a few system calls; a
/// host that opens a root right after probing it should retry the open once.
pub fn probe_root(data_root: impl AsRef<Path>) -> Result<RootProbe> {
    let path = data_root.as_ref();
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(RootProbe::Missing)
        }
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_dir() {
        return Err(StorageError::new(
            "PATH_REJECTED",
            "Data root is not a directory",
        ));
    }
    let path = fs::canonicalize(path)?;
    let lock_path = path.join(LOCK_FILE);
    no_symlink(&lock_path)?;
    match File::open(&lock_path) {
        // The shared lock is dropped with the file, before this returns.
        Ok(lock) if lock.try_lock_shared().is_err() => return Ok(RootProbe::Locked),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let mut projects = 0;
    for entry in fs::read_dir(&path)? {
        let entry = entry?;
        let slug = entry.file_name().to_string_lossy().to_string();
        if validate_slug(&slug).is_err() || !entry.file_type()?.is_dir() {
            continue;
        }
        if fs::symlink_metadata(entry.path().join("db.sql")).is_ok_and(|m| m.is_file()) {
            projects += 1;
        }
    }
    Ok(RootProbe::Available { projects })
}

#[cfg(test)]
#[path = "root_probe_tests.rs"]
mod tests;
