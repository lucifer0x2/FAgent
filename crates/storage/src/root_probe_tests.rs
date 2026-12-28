use super::*;
use std::time::SystemTime;

/// Every path under `root` with its size and modification time, so a probe that wrote,
/// created or touched anything shows up as a difference.
fn listing(root: &Path) -> Vec<(PathBuf, u64, Option<SystemTime>)> {
    let mut entries = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            let metadata = fs::symlink_metadata(entry.path()).unwrap();
            if metadata.is_dir() {
                pending.push(entry.path());
            }
            entries.push((entry.path(), metadata.len(), metadata.modified().ok()));
        }
    }
    entries.sort();
    entries
}

#[test]
fn a_missing_root_is_reported_and_not_created() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("data");
    assert_eq!(probe_root(&root).unwrap(), RootProbe::Missing);
    assert!(!root.exists());
    assert!(listing(parent.path()).is_empty());
}

#[test]
fn an_empty_root_is_available_and_gains_no_lock_file() {
    let root = tempfile::tempdir().unwrap();
    assert_eq!(
        probe_root(root.path()).unwrap(),
        RootProbe::Available { projects: 0 }
    );
    assert!(listing(root.path()).is_empty());
}

#[test]
fn a_root_held_by_a_store_is_locked_and_counted_once_released() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).unwrap();
    store.create_project("alpha", "Alpha").unwrap();
    store.create_project("beta", "Beta").unwrap();
    assert_eq!(probe_root(root.path()).unwrap(), RootProbe::Locked);
    drop(store);
    // Entries that are not projects are skipped, as `list_projects` skips them.
    fs::create_dir(root.path().join("Not A Slug")).unwrap();
    fs::create_dir(root.path().join("empty")).unwrap();
    let before = listing(root.path());
    assert_eq!(
        probe_root(root.path()).unwrap(),
        RootProbe::Available { projects: 2 }
    );
    assert_eq!(listing(root.path()), before);
    // The probe released its shared lock: the root opens again.
    let reopened = Store::open(root.path()).unwrap();
    assert_eq!(reopened.list_projects().unwrap().len(), 2);
}

#[test]
fn a_file_is_not_a_data_root() {
    let parent = tempfile::tempdir().unwrap();
    let file = parent.path().join("data");
    fs::write(&file, b"not a directory").unwrap();
    let error = probe_root(&file).unwrap_err();
    assert_eq!(error.code, "PATH_REJECTED");
}
