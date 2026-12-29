//! `svg` through the whole of a batch.
use super::*;
use crate::state::Config;
use fagent_storage::Store;
use std::path::{Path, PathBuf};

/// Stands in the markup alone, never in what it converts to.
const MARK: &str = "never-stored";
const OUTLINE: &str =
    "d='M7 7h7' fill='none' stroke='currentColor' stroke-linecap='round' stroke-linejoin='round'";
const SOLID: &str = "d='M7 7h7v7z'";

/// A path with these attributes as an icon.
fn drawn(path: &str) -> String {
    format!("<svg viewBox='0 0 24 24'><!-- {MARK} --><path {path}/></svg>")
}

struct Design {
    root: tempfile::TempDir,
    state: AppState,
    project: String,
}

impl Design {
    /// A page `home` with the frame `bar`, at revision 1.
    async fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open(root.path()).unwrap();
        let project = store.create_project("icons", "Icons").unwrap();
        let project = project.id().to_owned();
        let state = AppState::new(store, Config::new(root.path().into(), 0));
        let design = Self {
            root,
            state,
            project,
        };
        let seed = json!({"source":"@token ink #111827\npage#home\n  frame#bar 320x56 row\n"});
        assert_eq!(design.send("seed", seed).await["committedRevision"], 1);
        design
    }

    fn inbox(&self) -> PathBuf {
        self.root.path().join("icons/inbox")
    }

    fn file(&self, name: &str, shape: &str) {
        std::fs::write(self.inbox().join(name), drawn(shape)).unwrap();
    }

    /// The result of a batch, or its `{"error":…}`.
    async fn send(&self, key: &str, input: Value) -> Value {
        let name = match input.get("path") {
            Some(_) => "apply_batch_file",
            None => "apply_batch",
        };
        let mut args = json!({"projectId":self.project,"idempotencyKey":key});
        let input = input.as_object().unwrap().clone();
        args.as_object_mut().unwrap().extend(input);
        match run(&self.state, name, args).await {
            Ok(batch) => batch.result,
            Err(error) => error.value(),
        }
    }

    fn props(&self, id: &str) -> Value {
        let read = self.state.store.snapshot(&self.project).unwrap();
        json!(read.nodes.iter().find(|node| node.id == id).unwrap().props)
    }

    fn revision(&self) -> u64 {
        self.state
            .store
            .project_meta(&self.project)
            .unwrap()
            .revision
    }

    /// Fails when the markup, or the key `svg`, is in any file of the project but the inbox.
    fn nothing_of_the_markup_is_stored(&self) {
        fn scan(dir: &Path, seen: &mut usize) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    if path.file_name().unwrap() != "inbox" {
                        scan(&path, seen);
                    }
                    continue;
                }
                let bytes = std::fs::read(&path).unwrap();
                let has = |text: &str| bytes.windows(text.len()).any(|w| w == text.as_bytes());
                assert!(!has(MARK) && !has("\"svg\""), "{}", path.display());
                *seen += usize::from(has("M7 7h7"));
            }
        }
        let mut seen = 0;
        scan(self.root.path(), &mut seen);
        assert!(seen > 0, "the path is stored");
    }
}

fn icon(id: &str, props: Value) -> Value {
    json!({"op":"create_node","id":id,"kind":"vector","parentId":"bar","props":props})
}

#[tokio::test]
async fn every_kind_of_batch_stores_only_what_the_markup_converts_to() {
    let d = Design::new().await;
    d.file("a.svg", OUTLINE);
    let inline = drawn(SOLID);
    // OCD and JSON in one batch, previewed and committed.
    let source =
        format!("@in bar\n  vector#a 16x16 svg=a.svg stroke=$ink\n  vector#b svg=\"{inline}\"\n");
    let mut both = json!({"source":source,"operations":[icon("c", json!({"svg":"a.svg"}))]});
    let listed = json!({"stroke":["a","c"],"fill":["b"]});
    both["dryRun"] = json!(true);
    let dry = d.send("both", both.clone()).await;
    assert_eq!(
        (&dry["dryRun"], &dry["svg"]),
        (&json!(true), &listed),
        "{dry}"
    );
    assert_eq!(d.revision(), 1);
    both.as_object_mut().unwrap().remove("dryRun");
    let made = d.send("both", both).await;
    assert_eq!(
        (&made["committedRevision"], &made["svg"]),
        (&json!(2), &listed),
        "{made}"
    );
    assert_eq!(made["changedIds"], dry["changedIds"]);
    assert!(!made.to_string().contains("M7"), "{made}");
    assert_eq!(
        d.props("a"),
        json!({"width":16,"height":16,"stroke":{"color":{"tokenId":"ink"}},"path":"M7 7h7"})
    );
    // Nobody gave it a color, so the default one is stored.
    assert_eq!(d.props("b"), json!({"path":"M7 7h7v7z","fill":"#182230"}));

    // A scoped batch, and both kinds of batch file.
    let source = "@in bar\n  vector#d svg=a.svg\n";
    let scoped = json!({"source":source,"pageIds":["home"],"expectedRevision":2,"strict":true});
    let made = d.send("scoped", scoped).await;
    assert_eq!(made["svg"], json!({"stroke":["d"]}), "{made}");
    assert_eq!(made["editGuard"]["expectedRevision"], 3, "{made}");
    std::fs::write(d.inbox().join("e.ocd"), source.replace("#d", "#e")).unwrap();
    let ops = json!([icon("f", json!({"svg":inline}))]).to_string();
    std::fs::write(d.inbox().join("f.json"), ops).unwrap();
    for (path, listed) in [
        ("e.ocd", json!({"stroke":["e"]})),
        ("f.json", json!({"fill":["f"]})),
    ] {
        let made = d.send(&path.replace('.', "-"), json!({"path":path})).await;
        assert_eq!(
            (&made["replayed"], &made["svg"]),
            (&json!(false), &listed),
            "{made}"
        );
    }
    d.nothing_of_the_markup_is_stored();
    let args = json!({"projectId":d.project,"sinceRevision":1,"includeOperations":true});
    let changes = crate::reads::changes::read(&d.state, args).await.unwrap();
    let changes = changes.to_string();
    assert!(changes.contains("M7 7h7"), "{changes}");
    assert!(
        !changes.contains("svg") && !changes.contains(MARK),
        "{changes}"
    );
}

#[tokio::test]
async fn the_key_covers_what_the_file_converts_to() {
    let d = Design::new().await;
    d.file("a.svg", OUTLINE);
    let batch = || json!({"source":"@in bar\n  vector#a svg=a.svg\n"});
    let mut first = d.send("icon", batch()).await;
    assert_eq!(first["replayed"], false, "{first}");
    // The same file, and one that differs only in what is not drawn.
    first["replayed"] = json!(true);
    assert_eq!(d.send("icon", batch()).await, first);
    d.file("a.svg", &format!("class='x' {OUTLINE}"));
    assert_eq!(d.send("icon", batch()).await, first);
    // The converted operation itself is the same request; it names no svg.
    let props = json!({"path":"M7 7h7","stroke":{"color":"#182230"}});
    let written = json!({"operations":[icon("a", props)]});
    let replay = d.send("icon", written).await;
    assert_eq!(replay["replayed"], true, "{replay}");
    assert!(replay.get("svg").is_none(), "{replay}");
    d.file("a.svg", &OUTLINE.replace("h7", "h8"));
    let changed = d.send("icon", batch()).await;
    assert_eq!(
        changed["error"]["code"], "IDEMPOTENCY_KEY_REUSED",
        "{changed}"
    );
    // Without the file there is no request to compare, as for a batch file.
    std::fs::remove_file(d.inbox().join("a.svg")).unwrap();
    let gone = d.send("icon", batch()).await;
    assert_eq!(gone["error"]["code"], "FILE_NOT_FOUND", "{gone}");
    assert_eq!(d.revision(), 2);
}

#[tokio::test]
async fn mistakes_are_told_together_with_their_places_and_write_nothing() {
    let d = Design::new().await;
    d.file("ok.svg", SOLID);
    let source = format!(
        "@in bar\n  vector#a svg=\"<svg viewBox='0 0 24 24'><!-- {MARK} --><use/></svg>\"\n  vector#b svg=ok.svg\n  vector#c svg=missing.svg\n  frame#d 8x8 svg=ok.svg\n@set bar svg=ok.svg\n"
    );
    let operations = json!([icon("e", json!({"svg":"../ok.svg"}))]);
    let args = json!({"source":source,"operations":operations});
    let failed = d.send("bad", args.clone()).await;
    let error = &failed["error"];
    assert_eq!(
        (&error["code"], &error["field"], &error["message"]),
        (
            &json!("VALIDATION_FAILED"),
            &json!("props.svg"),
            &json!("<use> on line 1 is not supported: a vector takes shapes with solid colors. Import a PNG instead")
        ),
        "{failed}"
    );
    let place = |e: &Value| {
        let field = |key: &str| e[key].clone();
        json!([
            field("code"),
            field("nodeId"),
            field("opIndex"),
            field("line"),
            field("column")
        ])
    };
    assert_eq!(place(error), json!(["VALIDATION_FAILED", "a", 0, 2, 3]));
    let others = error["otherErrors"].as_array().unwrap();
    let others: Vec<Value> = others.iter().map(place).collect();
    assert_eq!(
        json!(others),
        json!([
            ["FILE_NOT_FOUND", "c", 2, 4, 3],
            ["VALIDATION_FAILED", "d", 3, 5, 3],
            ["VALIDATION_FAILED", "bar", 4, 6, 1],
            // Of the JSON operations, which have no line.
            ["PATH_REJECTED", "e", 0, null, null],
        ])
    );
    assert!(!failed.to_string().contains(MARK), "{failed}");
    let root = d.root.path().to_str().unwrap();
    assert!(!failed.to_string().contains(root), "{failed}");
    assert_eq!(d.revision(), 1);

    // An instance is no vector either, and an override has no svg.
    let source = "@in home\n  comp#m 8x8\n    vector#i svg=ok.svg\n@in bar\n  use#u m";
    let used = d
        .send("bad", json!({"source":format!("{source} svg=ok.svg\n")}))
        .await;
    assert_eq!(
        used["error"]["message"], "Only a vector takes svg",
        "{used}"
    );
    let markup = drawn(SOLID);
    let over = d
        .send(
            "bad",
            json!({"source":format!("{source} i.svg=\"{markup}\"\n")}),
        )
        .await;
    assert_eq!(over["error"]["nodeId"], "u", "{over}");
    assert!(!over.to_string().contains(MARK), "{over}");
    assert_eq!(d.revision(), 1);
}

/// The lines that compiled are previewed with their markup converted: what else is wrong with
/// them is told, and nothing that only the missing drawing would cause.
#[tokio::test]
async fn a_source_with_errors_tells_those_of_its_markup_too() {
    let d = Design::new().await;
    d.file("ok.svg", SOLID);
    let source = "@in bar\n  vector#a svg=ok.svg stroke=$never\n  vector#b svg=\"<svg viewBox='0 0 24 24'><use/></svg>\"\n  vector#c svg=missing.svg fill=$ink\n  rect#r 8x8 colr=1\n@note b \"Is this the right one?\"\n";
    let operations = json!([icon("d", json!({"svg":7}))]);
    let args = json!({"source":source,"operations":operations});
    let failed = d.send("bad", args).await;
    let error = &failed["error"];
    assert_eq!(error["message"], "Unknown key `colr`", "{failed}");
    let others = error["otherErrors"].as_array().unwrap();
    let place = |e: &Value| (e["nodeId"].clone(), e["field"].clone(), e["line"].clone());
    let others: Vec<_> = others.iter().map(place).collect();
    assert_eq!(others.len(), 4, "{failed}");
    assert_eq!((&others[0].0, &others[0].2), (&json!("a"), &json!(2)));
    let svg = || json!("props.svg");
    assert_eq!(others[1], (json!("b"), svg(), json!(3)));
    assert_eq!(others[2], (json!("c"), svg(), json!(4)));
    assert_eq!(others[3], (json!("d"), svg(), Value::Null));
    assert_eq!(d.revision(), 1);
}

/// Who wrote `svg` has no `stroke` and no `path[0]`: what a commit refuses there is told of the file.
#[tokio::test]
async fn a_stroke_that_storage_would_refuse_is_an_error_of_the_svg() {
    let d = Design::new().await;
    let line = "d='M3 3h9v9z' stroke='red'";
    let other = "/><path d='M1 1h2v2z'";
    for (key, value) in [("stroke-width", "200000"), ("stroke-dasharray", "1 20000")] {
        // The first becomes the stroke of the node, the second one of an entry of its path.
        for more in ["", other] {
            let shapes = format!("{line} {key}='{value}'{more}");
            let svg = json!({"svg":drawn(&shapes)});
            let failed = d.send("wide", json!({"operations":[icon("a", svg)]})).await;
            let error = &failed["error"];
            assert_eq!(error["field"], "props.svg", "{failed}");
            let message = error["message"].as_str().unwrap();
            let start = format!("{key} on <path> on line 1 is not supported: a vector takes ");
            assert!(message.starts_with(&start), "{message}");
        }
    }
}
