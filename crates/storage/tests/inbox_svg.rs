//! The SVG files of vectors in a project's inbox: the rules of batch files, with wording and a
//! limit of their own, on both engines.
mod postgres_support;
use fagent_storage::*;
use std::{fs, path::Path};

fn check_svg_files(p: &ProjectHandle, inbox: &Path) {
    let read = p.svg_files().unwrap();
    let refused = |path: &str| {
        let error = read(path).unwrap_err();
        assert!(error.message.starts_with("SVG "), "{}", error.message);
        error
    };
    fs::create_dir(inbox.join("icons")).unwrap();
    fs::write(inbox.join("icons/a.svg"), "\u{feff}<svg/>").unwrap();
    assert_eq!(read("icons/a.svg").unwrap(), "<svg/>");
    let absolute = inbox.canonicalize().unwrap().join("icons/a.svg");
    assert_eq!(read(absolute.to_str().unwrap()).unwrap(), "<svg/>");

    let outside = inbox.parent().unwrap().join("outside.svg");
    fs::write(&outside, "<svg/>").unwrap();
    let outside = outside.canonicalize().unwrap();
    let mut rejected = vec!["../outside.svg", "./a.svg", "icons", ""];
    rejected.push(outside.to_str().unwrap());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, inbox.join("link.svg")).unwrap();
        std::os::unix::fs::symlink(inbox.join("icons"), inbox.join("linked")).unwrap();
        rejected.extend(["link.svg", "linked/a.svg"]);
    }
    for path in rejected {
        let error = refused(path);
        assert_eq!(error.code, "PATH_REJECTED", "{path:?}");
        assert!(error.message.contains("inboxDir"), "{}", error.message);
    }
    assert_eq!(refused("missing.svg").code, "FILE_NOT_FOUND");

    fs::write(inbox.join("largest.svg"), " ".repeat(MAX_SVG_BYTES)).unwrap();
    assert_eq!(read("largest.svg").unwrap().len(), MAX_SVG_BYTES);
    fs::write(inbox.join("large.svg"), " ".repeat(MAX_SVG_BYTES + 1)).unwrap();
    assert_eq!(refused("large.svg").message, "SVG file exceeds 64 KiB");
    fs::write(inbox.join("utf-16.svg"), [0xff, 0xfe, b'<', 0]).unwrap();
    let error = refused("utf-16.svg");
    assert_eq!(
        (error.code.as_str(), error.message.as_str()),
        ("VALIDATION_FAILED", "SVG file must be UTF-8 text")
    );
}

#[test]
fn sqlite_reads_svg_files_from_its_data_root_inbox() {
    let temp = tempfile::tempdir().unwrap();
    let storage = Storage::from(Store::open(temp.path()).unwrap());
    let p = storage.create_project("fixture", "Fixture").unwrap();
    check_svg_files(&p, &temp.path().join("fixture/inbox"));
}

#[test]
fn a_backend_without_an_inbox_root_says_what_to_do() {
    let temp = tempfile::tempdir().unwrap();
    let backend = SqliteBackend::new(Store::open(temp.path()).unwrap());
    let p = Storage::new(backend)
        .create_project("fixture", "Fixture")
        .unwrap();
    let error = p.svg_files().err().unwrap();
    assert_eq!(error.code, "STAGING_UNSUPPORTED");
    assert!(error.message.contains("send the markup itself"), "{error}");
    assert!(error.message.contains("--data-root DIR"), "{error}");
}

#[test]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
fn postgres_reads_svg_files_from_the_configured_inbox_root() {
    let temp = tempfile::tempdir().unwrap();
    let (_backend, storage) = postgres_support::setup();
    let storage = storage.with_inbox_root(temp.path());
    let p = postgres_support::project(&storage, "svg");
    let slug = storage.project_meta(p.id()).unwrap().slug;
    let inbox = temp.path().join(slug).join("inbox");
    // A missing inbox reads as a missing file.
    let error = p.svg_files().unwrap()("a.svg").unwrap_err();
    assert_eq!(error.code, "FILE_NOT_FOUND");
    fs::create_dir_all(&inbox).unwrap();
    check_svg_files(&p, &inbox);
}
