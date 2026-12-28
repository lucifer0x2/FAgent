use super::*;

/// A finished project in staging, and the directory of a slug that holds an inbox with a file.
fn staged() -> (tempfile::TempDir, tempfile::TempDir, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let staging = tempfile::tempdir_in(root.path()).unwrap();
    fs::write(staging.path().join("db.sql"), "project").unwrap();
    fs::create_dir(staging.path().join("assets")).unwrap();
    fs::write(staging.path().join("assets/hash"), "asset").unwrap();
    let destination = root.path().join("shop");
    fs::create_dir_all(destination.join("inbox")).unwrap();
    fs::write(destination.join("inbox/logo.png"), "mine").unwrap();
    (root, staging, destination)
}

fn read(path: PathBuf) -> Option<String> {
    fs::read_to_string(path).ok()
}

/// Finder, or a server of the other engine, may write there at any moment.
#[test]
fn a_file_that_appears_beside_the_inbox_costs_nothing() {
    let (_root, staging, destination) = staged();
    fs::write(destination.join(".DS_Store"), "finder").unwrap();
    let moved = move_beside_inbox(staging.path(), &destination);
    drop(staging);
    assert_eq!(
        read(destination.join("inbox/logo.png")).as_deref(),
        Some("mine")
    );
    moved.unwrap();
    let files = ["db.sql", "assets/hash", ".DS_Store"].map(|name| read(destination.join(name)));
    assert_eq!(
        files,
        ["project", "asset", "finder"].map(|s| Some(s.into()))
    );
}

#[test]
fn a_failed_import_leaves_the_inbox_and_no_part_of_a_project() {
    // What is in the way.
    for taken in ["assets/other", "db.sql/other", "db.sql"] {
        let (_root, staging, destination) = staged();
        fs::create_dir_all(destination.join(taken).parent().unwrap()).unwrap();
        fs::write(destination.join(taken), "other").unwrap();
        move_beside_inbox(staging.path(), &destination).unwrap_err();
        drop(staging);
        let files = ["inbox/logo.png", taken, "assets/hash"].map(|n| read(destination.join(n)));
        assert_eq!(
            files,
            [Some("mine".into()), Some("other".into()), None],
            "{taken}"
        );
    }
}
