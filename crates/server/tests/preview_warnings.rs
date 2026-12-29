//! The `warnings` of a `preview`: only what the picture shows, counted before the list is cut,
//! the same on both render backends and both storage backends, for exports and for batches.
mod fake_worker;
#[allow(dead_code)]
mod native_support;
use fagent_server::{router, AppState, Config, RenderBackend};
use fagent_storage::{PostgresBackend, Storage};
use native_support::{native, Mcp, Server};
use serde_json::{json, Value};

/// A text ten characters long, wider than its box when `width` is small.
fn text(id: &str, parent: &str, width: u32, extra: Value) -> Value {
    let mut props = json!({"x":0,"y":0,"text":"0123456789","textWrap":"nowrap","width":width,"height":30,"fontId":"font_bundled","fontSize":10,"lineHeight":12});
    let extra = extra.as_object().unwrap().clone();
    props.as_object_mut().unwrap().extend(extra);
    json!({"op":"create_node","id":id,"kind":"text","parentId":parent,"props":props})
}

fn group(id: &str, width: u32) -> Value {
    json!({"op":"create_node","id":id,"kind":"group","parentId":"frame","props":{"x":0,"y":0,"width":width,"height":40}})
}

/// One group per case, all in the same frame.
fn design() -> Value {
    let mut ops = vec![
        json!({"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}}),
        json!({"op":"create_node","id":"frame","kind":"frame","parentId":"page","props":{"width":300,"height":60,"fill":"#ffffff"}}),
        group("clean", 150),
        text("fits", "clean", 150, json!({})),
        group("sibling", 150),
        text("wide", "sibling", 20, json!({})),
        group("hiding", 150),
        text("ghost", "hiding", 20, json!({"visible":false})),
        group("loud", 150),
        text("meant", "loud", 20, json!({})),
        json!({"op":"create_note","id":"n","nodeId":"meant","text":"Intentional overflow: lettering"}),
        group("flat", 0),
        text("in-flat", "flat", 20, json!({})),
        group("many", 150),
    ];
    ops.extend((0..6).map(|i| text(&format!("m{i}"), "many", 20, json!({}))));
    json!(ops)
}

/// Text that is cut, or not drawn, in one picture and whole in another, with what clips each.
fn cuts() -> Value {
    let inside = |id: &str, kind: &str, props: Value| json!({"op":"create_node","id":id,"kind":kind,"parentId":"cuts","props":props});
    json!([
        {"op":"create_node","id":"cuts","kind":"frame","parentId":"page","props":{"width":300,"height":60}},
        inside("narrow", "frame", json!({"x":0,"y":0,"width":20,"height":40})),
        text("long", "narrow", 120, json!({})),
        inside("unseen", "group", json!({"x":0,"y":0,"width":150,"height":40,"opacity":0})),
        text("spill", "unseen", 20, json!({})),
        inside("edge", "group", json!({"x":0,"y":0,"width":20,"height":40})),
        text("out", "edge", 120, json!({})),
        {"op":"create_node","id":"open","kind":"frame","parentId":"page","props":{"width":20,"height":60,"clip":false}},
        text("past", "open", 120, json!({})),
    ])
}

async fn export(s: &Mcp, p: &str, nodes: Value) -> Value {
    let args = json!({"projectId":p,"nodeIds":nodes,"preview":256});
    loop {
        let result = s.result("export_nodes", args.clone()).await;
        let value = result["structuredContent"].clone();
        let exports = value["exports"].as_array().unwrap();
        if exports.iter().all(|e| e["status"] != "pending") {
            let image = result["content"].get(1).is_some();
            assert_eq!(image, value.get("preview").is_some(), "{value}");
            return value;
        }
    }
}

async fn check(s: &Mcp, p: &str) {
    let ask = json!({"projectId":p,"expectedRevision":0,"idempotencyKey":"design","operations":design(),"preview":256});
    let written = s.call("apply_batch", ask).await;
    assert_eq!(written["committedRevision"], 1, "{written}");
    let frame = &written["preview"];
    assert_eq!(frame["nodeIds"], json!(["frame"]), "{written}");
    // wide, in-flat and the six of `many`; not the hidden, the intended or the fitting text.
    assert_eq!(frame["warnings"]["total"], 8, "{frame}");
    assert_eq!(frame["warnings"]["items"].as_array().unwrap().len(), 5);

    let clean = json!({"total":0,"items":[]});
    for quiet in ["clean", "hiding", "loud"] {
        let shown = export(s, p, json!([quiet])).await;
        assert_eq!(shown["preview"]["warnings"], clean, "{quiet}: {shown}");
    }
    let shown = export(s, p, json!(["clean", "sibling"])).await;
    let warnings = &shown["preview"]["warnings"];
    assert_eq!(warnings["total"], 1, "{shown}");
    let item = &warnings["items"][0];
    assert_eq!(
        (&item["code"], &item["severity"], &item["nodeId"]),
        (
            &json!("TEXT_CONTENT_OUTSIDE_BOX"),
            &json!("warning"),
            &json!("wide")
        )
    );
    assert!(item["outsideBy"]["right"].as_f64().unwrap() > 1.0, "{item}");

    let shown = export(s, p, json!(["many"])).await;
    let warnings = &shown["preview"]["warnings"];
    assert_eq!(warnings["total"], 6, "{shown}");
    assert_eq!(warnings["items"].as_array().unwrap().len(), 5);

    // A failed export shows nothing, so its warning is not one of the picture's.
    let shown = export(s, p, json!(["flat", "clean"])).await;
    assert_eq!(shown["exports"][0]["error"]["code"], "EMPTY_BOUNDS");
    assert_eq!(shown["preview"]["nodeIds"], json!(["clean"]));
    assert_eq!(shown["preview"]["warnings"], clean, "{shown}");
    let shown = export(s, p, json!(["flat"])).await;
    assert!(shown.get("preview").is_none(), "nothing was shown: {shown}");
    // The option alone adds them.
    let plain = json!({"projectId":p,"nodeIds":["many"],"waitMs":10_000});
    let plain = s.call("export_nodes", plain).await;
    assert!(!plain.to_string().contains("warnings"), "{plain}");
}

/// A picture is drawn without the ancestors of its node and cut at its edges: a clip or an
/// invisible node above it neither causes nor hides a warning, and its own edge does.
async fn check_cuts(s: &Mcp, p: &str, revision: u64) {
    let ask = json!({"projectId":p,"expectedRevision":revision,"idempotencyKey":"cuts","operations":cuts(),"preview":256});
    let written = s.call("apply_batch", ask).await;
    assert_eq!(written["committedRevision"], revision + 1, "{written}");
    let whole = |shown: &Value| {
        let items = shown["preview"]["warnings"]["items"].as_array().unwrap();
        let told = items.iter().map(|item| {
            let past = item["outsideBy"].is_object();
            json!([item["nodeId"], past, item["clipNodeIds"]])
        });
        json!(told.collect::<Vec<_>>())
    };
    // The whole frames: what narrow cuts, and what the edge of open cuts.
    assert_eq!(
        whole(&written),
        json!([["long", false, ["narrow"]], ["past", false, ["open"]]]),
        "{written}"
    );
    for (node, told) in [
        ("long", json!([])),
        ("narrow", json!([["long", false, ["narrow"]]])),
        ("spill", json!([["spill", true, ["spill"]]])),
        ("unseen", json!([])),
        ("edge", json!([["out", false, ["edge"]]])),
        ("out", json!([])),
        ("open", json!([["past", false, ["open"]]])),
    ] {
        let shown = export(s, p, json!([node])).await;
        assert_eq!(whole(&shown), told, "{node}: {shown}");
        let total = &shown["preview"]["warnings"]["total"];
        assert_eq!(*total, told.as_array().unwrap().len(), "{node}: {shown}");
    }
}

#[tokio::test]
async fn warnings_are_those_of_the_picture_on_the_native_backend() {
    let s = Server::start().await;
    let p = s.project().await;
    check(&s, &p).await;
    check_cuts(&s, &p, 1).await;
    let glyph = json!([text("odd", "clean", 150, json!({"text":"🦄"}))]);
    let ask = json!({"projectId":p,"expectedRevision":2,"idempotencyKey":"odd","operations":glyph});
    s.call("apply_batch", ask).await;
    let shown = export(&s, &p, json!(["clean"])).await;
    let warnings = &shown["preview"]["warnings"];
    assert_eq!(warnings["total"], 1, "{shown}");
    assert_eq!(warnings["items"][0]["code"], "MISSING_GLYPH");
    assert_eq!(warnings["items"][0]["nodeId"], "odd");
}

#[tokio::test]
async fn warnings_are_those_of_the_picture_on_the_chromium_backend() {
    let workspace = fake_worker::workspace();
    let s = Server::configured(RenderBackend::Chromium, |config| {
        config.workspace = workspace.path().into();
    })
    .await;
    let p = s.project().await;
    check(&s, &p).await;
    check_cuts(&s, &p, 1).await;
}

/// Vectors, which this backend leaves out, are told for each picture that lacks one, also where the
/// whole frame would not show it.
#[tokio::test]
async fn missing_vectors_are_told_for_the_picture_that_lacks_them() {
    let workspace = fake_worker::workspace();
    let s = Server::configured(RenderBackend::Chromium, |config| {
        config.workspace = workspace.path().into();
    })
    .await;
    let p = s.project().await;
    let source =
        "page#page\n  frame#frame 300x60\n    group#unseen 150x40 x=0 y=0 opacity=0\n      \
        vector#icon 24x24 x=0 y=0 path=M0,0h9";
    let ask = json!({"projectId":p,"idempotencyKey":"icon","source":source,"preview":256});
    let written = s.call("apply_batch", ask).await;
    assert_eq!(written["preview"]["warnings"]["total"], 0, "{written}");
    for (node, told) in [("unseen", 0), ("icon", 1)] {
        let shown = export(&s, &p, json!([node])).await;
        let warnings = &shown["preview"]["warnings"];
        assert_eq!(warnings["total"], told, "{node}: {shown}");
        let file = &shown["exports"][0]["files"][0];
        assert_eq!(file.get("diagnostics").is_some(), told == 1, "{shown}");
        if told == 1 {
            assert_eq!(warnings["items"][0]["code"], "VECTOR_NOT_DRAWN");
            assert_eq!(warnings["items"][0]["nodeId"], "icon");
        }
    }
}

/// So is each PNG of a box whose corners or dashes this backend knows nothing of. An SVG file has them.
#[tokio::test]
async fn a_file_says_what_it_lacks_of_a_box() {
    let workspace = fake_worker::workspace();
    let s = Server::configured(RenderBackend::Chromium, |config| {
        config.workspace = workspace.path().into();
    })
    .await;
    let p = s.project().await;
    let boxed = |id: &str, y: u32, more: Value| {
        let mut props = json!({"x":0,"y":y,"width":40,"height":30,"radius":8,"fill":"#2456d6"});
        let more = more.as_object().unwrap().clone();
        props.as_object_mut().unwrap().extend(more);
        json!({"op":"create_node","id":id,"kind":"rectangle","parentId":"frame","props":props})
    };
    let dots = json!({"color":"#111111","width":2,"dash":[0.01,8],"cap":"round"});
    let solid = json!({"color":"#111111","width":2});
    let nodes = json!([
        {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
        {"op":"create_node","id":"frame","kind":"frame","parentId":"page",
            "props":{"width":300,"height":300}},
        boxed("plain", 0, json!({"stroke":solid})),
        boxed("smooth", 40, json!({"cornerSmoothing":0.6})),
        boxed("both", 80, json!({"cornerSmoothing":1,"stroke":dots})),
        boxed("ghost", 120, json!({"cornerSmoothing":1,"opacity":0})),
    ]);
    assert_eq!(s.batch(&p, 0, nodes).await["committedRevision"], 1);
    let without = |id: &str, nodes: &str, property: &str| {
        format!(
            "CANVAS_NOT_DRAWN node={id} {nodes} {property} in this PNG: this server draws with \
             Chromium. Start it with RENDER_BACKEND=vello, or export SVG"
        )
    };
    let (one, two) = ("1 node is without its", "2 nodes are without their");
    let corners = "cornerSmoothing";
    for (node, told) in [
        ("plain", vec![]),
        ("smooth", vec![without("smooth", one, corners)]),
        (
            "both",
            vec![
                without("both", one, corners),
                without("both", one, "stroke"),
            ],
        ),
        (
            "frame",
            vec![
                without("smooth", two, corners),
                without("both", one, "stroke"),
            ],
        ),
    ] {
        let args =
            json!({"projectId":p,"nodeIds":[node],"settings":[{},{"format":"svg"}],"preview":256});
        let shown = s.call("export_nodes", args).await;
        let files = &shown["exports"][0]["files"];
        let png = files[0].get("diagnostics").cloned().unwrap_or(json!([]));
        assert_eq!(png, json!(told), "{node}: {shown}");
        let svg = files[1]["diagnostics"].as_array().into_iter().flatten();
        let svg: Vec<_> = svg
            .filter(|line| line.as_str().unwrap().contains("NOT_DRAWN"))
            .collect();
        assert!(svg.is_empty(), "{node}: {svg:?}");
        let warnings = &shown["preview"]["warnings"];
        assert_eq!(warnings["total"], told.len(), "{node}: {shown}");
    }
    let job = s.render(&p, 1, "default").await;
    let found = job["diagnostics"].as_array().unwrap().iter();
    let found: Vec<_> = found
        .filter(|item| item["code"] == "CANVAS_NOT_DRAWN")
        .map(|item| (&item["property"], &item["count"], &item["nodeIds"]))
        .collect();
    assert_eq!(
        json!(found),
        json!([
            [corners, 3, ["smooth", "both", "ghost"]],
            ["stroke", 1, ["both"]]
        ])
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires fresh PostgreSQL via scripts/task19-check.sh"]
async fn warnings_are_those_of_the_picture_on_postgres() {
    let dsn = std::env::var("TASK19_POSTGRES_URL").expect("fresh real PostgreSQL required");
    let storage =
        tokio::task::spawn_blocking(move || Storage::new(PostgresBackend::connect(&dsn).unwrap()))
            .await
            .unwrap();
    let root = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = Config::for_backend(root.path().into(), port, native());
    let url = config.base_url.clone();
    let state = AppState::new(storage, config);
    let app = router(state.clone());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let s = Mcp::connect(url).await;
    let slug = format!("warnings-{}", uuid::Uuid::new_v4().simple());
    let created = s
        .call("create_project", json!({"slug":slug,"name":"Warnings"}))
        .await;
    let p = created["projectId"].as_str().unwrap();
    check(&s, p).await;

    // The batch picture on this storage: a deletion, and its replay after a later commit.
    let gone = json!({"projectId":p,"expectedRevision":1,"idempotencyKey":"gone","operations":[{"op":"delete_subtree","id":"many"}],"preview":256});
    let first = s.call("apply_batch", gone.clone()).await;
    assert_eq!(first["preview"]["nodeIds"], json!(["frame"]), "{first}");
    assert_eq!(first["preview"]["warnings"]["total"], 2, "{first}");
    let later = json!([{"op":"delete_subtree","id":"sibling"}]);
    s.batch(p, 2, later).await;
    let again = s.call("apply_batch", gone).await;
    assert_eq!(again["replayed"], true, "{again}");
    assert_eq!(again["preview"], first["preview"]);
    check_cuts(&s, p, 3).await;
    state.begin_shutdown();
    task.abort();
}
