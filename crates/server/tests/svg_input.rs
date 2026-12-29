//! `svg` on a new vector over MCP (Task 61, phase 4): files of the inbox under the guards of
//! batch files, replay by what they convert to, and the result's list of what recolors the icons.
#[allow(dead_code)]
mod support;
use serde_json::{json, Value};
use std::{fs, path::PathBuf};
use support::Server;

const OUTLINE: &str = "<svg viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2'><path d='M3 3h9'/></svg>";
const SOLID: &str = "<svg viewBox='0 0 24 24'><path d='M3 3h9v9z'/></svg>";
const COLORS: &str = "<svg viewBox='0 0 24 24'><path fill='#ff0000' d='M3 3h9v9z'/><path fill='#00ff00' d='M1 1h2v2z'/></svg>";
/// Where the icons go: two lines, and two operations.
const FRAME: &str = "page#home\n  frame#bar 320x200\n";

fn inbox(s: &Server) -> PathBuf {
    s.root.path().join("test-project/inbox")
}

async fn send(s: &Server, project: &str, key: &str, input: Value) -> Value {
    let mut args = json!({"projectId":project,"idempotencyKey":key});
    let input = input.as_object().unwrap().clone();
    args.as_object_mut().unwrap().extend(input);
    s.call("apply_batch", args).await
}

async fn revision(s: &Server, project: &str) -> Value {
    s.call("get_outline", json!({"projectId":project})).await["revision"].clone()
}

/// AC 4: the file that a vector names is refused with the code that a batch file gets, and the
/// error says which node on which line.
#[tokio::test]
async fn svg_files_keep_the_guards_of_batch_files() {
    let s = Server::start().await;
    let p = s.project().await;
    let outside = s.root.path().join("outside.svg");
    fs::write(&outside, SOLID).unwrap();
    let absolute = fs::canonicalize(&outside).unwrap();
    let mut cases = vec![
        ("missing.svg", "FILE_NOT_FOUND"),
        ("../outside.svg", "PATH_REJECTED"),
        ("./a.svg", "PATH_REJECTED"),
        (absolute.to_str().unwrap(), "PATH_REJECTED"),
    ];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, inbox(&s).join("link.svg")).unwrap();
        cases.push(("link.svg", "PATH_REJECTED"));
    }
    for (name, code) in cases {
        let batch = json!({"projectId":p,"idempotencyKey":"file","path":name});
        let batch = s.call("apply_batch_file", batch).await;
        assert_eq!(batch["error"]["code"], code, "{name}: {batch}");
        for dry_run in [true, false] {
            let source = format!("{FRAME}    vector#icon svg={name}\n");
            let input = json!({"source":source,"dryRun":dry_run});
            let failed = send(&s, &p, "icon", input).await;
            let error = &failed["error"];
            assert_eq!(error["code"], code, "{name}: {failed}");
            assert_eq!(
                json!([
                    error["field"],
                    error["nodeId"],
                    error["opIndex"],
                    error["line"]
                ]),
                json!(["props.svg", "icon", 2, 3]),
                "{failed}"
            );
            assert!(error["message"].as_str().unwrap().starts_with("SVG "));
            assert!(!failed.to_string().contains("outside"), "{failed}");
        }
    }
    // The same in JSON operations, whose index is all the place they have.
    let icon = json!({"op":"create_node","id":"icon","kind":"vector","parentId":"bar",
        "props":{"svg":"missing.svg"}});
    let failed = send(&s, &p, "icon", json!({"source":FRAME,"operations":[icon]})).await;
    let error = &failed["error"];
    assert_eq!(
        json!([
            error["code"],
            error["nodeId"],
            error["opIndex"],
            error["line"]
        ]),
        json!(["FILE_NOT_FOUND", "icon", 0, null]),
        "{failed}"
    );
    fs::write(inbox(&s).join("large.svg"), " ".repeat(64 * 1024 + 1)).unwrap();
    let source = format!("{FRAME}    vector#icon svg=large.svg\n");
    let failed = send(&s, &p, "icon", json!({"source":source})).await;
    assert_eq!(
        failed["error"]["message"], "SVG file exceeds 64 KiB",
        "{failed}"
    );
    assert_eq!(revision(&s, &p).await, 0);
}

#[tokio::test]
async fn svg_belongs_to_a_new_vector_alone() {
    let s = Server::start().await;
    let p = s.project().await;
    fs::write(inbox(&s).join("a.svg"), SOLID).unwrap();
    let source = format!("{FRAME}    vector#old path=\"M0 0h9\"\n");
    let made = send(&s, &p, "seed", json!({"source":source})).await;
    assert_eq!(made["committedRevision"], 1, "{made}");
    assert!(made.get("svg").is_none(), "{made}");
    let changed = send(&s, &p, "set", json!({"source":"@set old svg=a.svg\n"})).await;
    let error = &changed["error"];
    assert_eq!(
        json!([
            error["code"],
            error["field"],
            error["nodeId"],
            error["line"]
        ]),
        json!(["VALIDATION_FAILED", "props.svg", "old", 1]),
        "{changed}"
    );
    assert!(error["message"].as_str().unwrap().contains("set path"));
    let source = format!("@in bar\n  frame#f 8x8 svg=\"{SOLID}\"\n");
    let framed = send(&s, &p, "frame", json!({"source":source})).await;
    let error = &framed["error"];
    assert_eq!(error["message"], "Only a vector takes svg", "{framed}");
    assert!(!framed.to_string().contains("viewBox"), "{framed}");
    assert_eq!(revision(&s, &p).await, 1);
}

/// AC 5, and that nothing of the markup is kept.
#[tokio::test]
async fn a_replay_returns_the_stored_result_and_a_changed_file_conflicts() {
    let s = Server::start().await;
    let p = s.project().await;
    fs::write(inbox(&s).join("a.svg"), OUTLINE).unwrap();
    let batch = || json!({"source":format!("{FRAME}    vector#a svg=a.svg\n")});
    let mut first = send(&s, &p, "icon", batch()).await;
    assert_eq!(first["replayed"], false, "{first}");
    assert_eq!(first["svg"], json!({"stroke":["a"]}), "{first}");
    first["replayed"] = json!(true);
    assert_eq!(send(&s, &p, "icon", batch()).await, first);
    // Another file with the same drawing is the same batch.
    fs::write(inbox(&s).join("a.svg"), format!("<!-- copy -->{OUTLINE}")).unwrap();
    assert_eq!(send(&s, &p, "icon", batch()).await, first);
    fs::write(inbox(&s).join("a.svg"), OUTLINE.replace("h9", "h8")).unwrap();
    let changed = send(&s, &p, "icon", batch()).await;
    assert_eq!(
        changed["error"]["code"], "IDEMPOTENCY_KEY_REUSED",
        "{changed}"
    );
    let found = json!({"projectId":p,"ids":["a"],"properties":["path","stroke","viewBox","svg"]});
    let found = s.call("find_nodes", found).await;
    let props = &found["matches"][0]["props"];
    assert_eq!(props["path"], "M3 3h9", "{found}");
    assert!(props.get("svg").is_none(), "{found}");
    let changes = json!({"projectId":p,"sinceRevision":0,"includeOperations":true});
    let changes = s.call("get_changes", changes).await.to_string();
    assert!(changes.contains("M3 3h9"), "{changes}");
    assert!(!changes.contains("svg"), "{changes}");
}

/// AC 6: what recolors each icon, twenty at most, and no path data.
#[tokio::test]
async fn the_result_lists_what_recolors_the_icons() {
    let s = Server::start().await;
    let p = s.project().await;
    for (name, markup) in [("a.svg", OUTLINE), ("b.svg", SOLID), ("c.svg", COLORS)] {
        fs::write(inbox(&s).join(name), markup).unwrap();
    }
    let icons = "    vector#a svg=a.svg\n    vector#b svg=b.svg\n    vector#c svg=c.svg\n";
    let source = format!("{FRAME}{icons}    vector#d svg=\"{OUTLINE}\"\n");
    let listed = json!({"stroke":["a","d"],"fill":["b"]});
    let dry = json!({"source":source,"dryRun":true});
    for input in [dry, json!({"source":source}), json!({"source":source})] {
        let result = send(&s, &p, "icons", input).await;
        assert_eq!(result["svg"], listed, "{result}");
        assert!(!result.to_string().contains("h9"), "{result}");
    }
    let many: String = (0..30)
        .map(|i| format!("  vector#m{i} svg=b.svg\n"))
        .collect();
    let many = json!({"source":format!("@in bar\n{many}")});
    let result = send(&s, &p, "many", many).await;
    assert_eq!(result["svg"]["count"], 30, "{result}");
    assert_eq!(result["svg"]["fill"].as_array().unwrap().len(), 20);
    // Icons with colors of their own leave nothing to say.
    let own = json!({"source":"@in bar\n  vector#own svg=c.svg\n"});
    let result = send(&s, &p, "own", own).await;
    assert_eq!(result["replayed"], false, "{result}");
    assert!(result.get("svg").is_none(), "{result}");
}
