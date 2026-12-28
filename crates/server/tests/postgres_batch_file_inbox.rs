//! On PostgreSQL, `apply_batch_file` reads `.json` and `.ocd` files from the local
//! `<data-root>/<slug>/inbox`, as on SQLite; a rejected path names `inboxDir`. The SVG files of vectors come from there too.
#[allow(dead_code)] // Only `start_with_inbox` and `call` are used here.
mod postgres_backend_support;
use postgres_backend_support::Server;
use serde_json::json;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
async fn postgres_applies_json_and_ocd_batch_files_from_the_inbox() {
    let root = tempfile::tempdir().unwrap();
    let server = Server::start_with_inbox(Some(root.path().into())).await;
    let slug = format!("batch-pg-{}", uuid::Uuid::new_v4().simple());
    let created = server
        .call("create_project", json!({"slug":slug,"name":"Batch"}))
        .await;
    let id = created["projectId"].as_str().unwrap().to_owned();
    // Created with the project.
    let inbox = root.path().join(&slug).join("inbox");
    let operations = json!([{"op":"create_node","id":"home","kind":"page","parentId":null,"props":{"name":"Home"}}]);
    std::fs::write(inbox.join("page.json"), operations.to_string()).unwrap();
    std::fs::write(
        inbox.join("frame.ocd"),
        "@in home\n  frame#hero 320x200 col\n",
    )
    .unwrap();
    let file = |revision: u64, key: &str, path: &str| json!({"projectId":id,"expectedRevision":revision,"idempotencyKey":key,"path":path});
    let page = server
        .call("apply_batch_file", file(0, "page", "page.json"))
        .await;
    assert_eq!(page["committedRevision"], 1, "{page}");
    // A failed batch commits nothing and leaves its key to the corrected one, below.
    std::fs::write(
        inbox.join("bad.ocd"),
        "@in home\n  frame#hero 320x200 r=-1\n",
    )
    .unwrap();
    let failed = server
        .call("apply_batch_file", file(1, "frame", "bad.ocd"))
        .await;
    assert_eq!(failed["error"]["line"], 2, "{failed}");
    let mut preview = file(1, "frame", "frame.ocd");
    preview["dryRun"] = json!(true);
    let dry = server.call("apply_batch_file", preview).await;
    assert_eq!(dry["dryRun"], true, "{dry}");
    let frame = server
        .call("apply_batch_file", file(1, "frame", "frame.ocd"))
        .await;
    assert_eq!(frame["committedRevision"], 2, "{frame}");
    let escape = server
        .call("apply_batch_file", file(2, "escape", "../page.json"))
        .await;
    assert_eq!(escape["error"]["code"], "PATH_REJECTED", "{escape}");
    let message = escape["error"]["message"].as_str().unwrap();
    assert!(message.contains("inboxDir from list_projects"), "{message}");
}

/// A server on PostgreSQL with a page `home` and its frame `bar`, and the project's inbox.
async fn with_frame() -> (Server, tempfile::TempDir, String, std::path::PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let server = Server::start_with_inbox(Some(root.path().into())).await;
    let slug = format!("svg-pg-{}", uuid::Uuid::new_v4().simple());
    let created = server
        .call("create_project", json!({"slug":slug,"name":"Icons"}))
        .await;
    let id = created["projectId"].as_str().unwrap().to_owned();
    let source = "page#home\n  frame#bar 320x200\n";
    let seed = json!({"projectId":id,"idempotencyKey":"seed","source":source});
    let seeded = server.call("apply_batch", seed).await;
    assert_eq!(seeded["committedRevision"], 1, "{seeded}");
    let inbox = root.path().join(&slug).join("inbox");
    (server, root, id, inbox)
}

/// Task 61, phase 4, AC 4: the codes of batch files, as on SQLite (`tests/svg_input.rs`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
async fn postgres_svg_files_keep_the_guards_of_batch_files() {
    let (server, root, id, inbox) = with_frame().await;
    let outside = root.path().join("outside.svg");
    std::fs::write(&outside, "<svg/>").unwrap();
    let absolute = std::fs::canonicalize(&outside).unwrap();
    let mut cases = vec![
        ("missing.svg", "FILE_NOT_FOUND"),
        ("../outside.svg", "PATH_REJECTED"),
        (absolute.to_str().unwrap(), "PATH_REJECTED"),
    ];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, inbox.join("link.svg")).unwrap();
        cases.push(("link.svg", "PATH_REJECTED"));
    }
    for (name, code) in cases {
        let batch = json!({"projectId":id,"idempotencyKey":"file","path":name});
        let batch = server.call("apply_batch_file", batch).await;
        assert_eq!(batch["error"]["code"], code, "{name}: {batch}");
        let source = format!("@in bar\n  vector#icon svg={name}\n");
        let icon = json!({"projectId":id,"idempotencyKey":"icon","source":source});
        let failed = server.call("apply_batch", icon).await;
        let error = &failed["error"];
        assert_eq!(
            json!([
                error["code"],
                error["field"],
                error["nodeId"],
                error["line"]
            ]),
            json!([code, "props.svg", "icon", 2]),
            "{name}: {failed}"
        );
    }
    let outline = server.call("get_outline", json!({"projectId":id})).await;
    assert_eq!(outline["revision"], 1, "{outline}");
}

/// Task 61, phase 4, AC 5.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
async fn postgres_replays_an_svg_file_and_refuses_a_changed_one() {
    let (server, _root, id, inbox) = with_frame().await;
    let file = |path: &str| {
        let markup = format!("<svg viewBox='0 0 24 24'><path d='{path}'/></svg>");
        std::fs::write(inbox.join("a.svg"), markup).unwrap();
    };
    let source = "@in bar\n  vector#a svg=a.svg\n";
    let batch = || json!({"projectId":id,"idempotencyKey":"icon","source":source});
    file("M3 3h9v9z");
    let mut first = server.call("apply_batch", batch()).await;
    assert_eq!(first["committedRevision"], 2, "{first}");
    assert_eq!(first["svg"], json!({"fill":["a"]}), "{first}");
    first["replayed"] = json!(true);
    assert_eq!(server.call("apply_batch", batch()).await, first);
    file("M3 3h8v8z");
    let changed = server.call("apply_batch", batch()).await;
    assert_eq!(
        changed["error"]["code"], "IDEMPOTENCY_KEY_REUSED",
        "{changed}"
    );
    let changes = json!({"projectId":id,"sinceRevision":1,"includeOperations":true});
    let changes = server.call("get_changes", changes).await.to_string();
    assert!(changes.contains("M3 3h9v9z"), "{changes}");
    assert!(!changes.contains("svg\""), "{changes}");
}
