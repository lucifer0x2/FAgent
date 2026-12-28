//! PostgreSQL keeps the inboxes of its projects, `<slug>/inbox`, in the data root that SQLite
//! uses as well. Such a directory is no SQLite project and does not take its slug.
mod common;
use common::*;
use std::{fs, path::Path};

/// What a project of the other engine leaves in the data root.
fn inbox(root: &Path, slug: &str) {
    let inbox = root.join(slug).join("inbox");
    fs::create_dir_all(&inbox).unwrap();
    fs::write(inbox.join("logo.png"), png()).unwrap();
}

#[test]
fn a_slug_with_only_an_inbox_is_free() {
    let (temp, store, project) = setup();
    for slug in ["shop", "copy"] {
        inbox(temp.path(), slug);
        let error = store.open_project(slug).err().unwrap();
        assert_eq!(error.code, "PROJECT_NOT_FOUND");
    }
    assert_eq!(store.list_projects().unwrap().len(), 1);

    let shop = store.create_project("shop", "Shop").unwrap();
    assert_eq!(shop.snapshot().unwrap().name, "Shop");
    let bundle = project.export_bundle().unwrap();
    let copy = store.import_bundle("copy", &bundle.bytes).unwrap();
    assert_eq!(copy.snapshot().unwrap().name, "Fixture");
    // The files stay where their owner put them.
    for slug in ["shop", "copy"] {
        let file = temp.path().join(slug).join("inbox").join("logo.png");
        assert_eq!(fs::read(file).unwrap(), png());
    }
    assert_eq!(store.list_projects().unwrap().len(), 3);
}

#[test]
fn a_directory_with_anything_else_is_not_taken_over() {
    let (temp, store, project) = setup();
    let bundle = project.export_bundle().unwrap();
    inbox(temp.path(), "shop");
    fs::write(temp.path().join("shop").join("notes.txt"), "mine").unwrap();
    for error in [
        store.create_project("shop", "Shop").err(),
        store.create_project("fixture", "Fixture").err(),
        store.import_bundle("shop", &bundle.bytes).err(),
    ] {
        assert_eq!(error.unwrap().code, "PROJECT_EXISTS");
    }
    assert!(!temp.path().join("shop").join("db.sql").exists());
}
