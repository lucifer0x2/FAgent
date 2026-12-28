//! `inspect_layout` with a frame, revision and viewport: one call that makes or reuses the
//! scene, waits and answers in rows, and says exactly what the job mode says.
#[allow(dead_code)]
mod native_support;
use native_support::Server;
use serde_json::{json, Value};

const KEYS: [&str; 4] = ["x", "y", "width", "height"];

/// A small frame with 250 overlapping texts and boxes (native paint is slow in a debug build), a hidden group, a placed theme, two overflowing
/// texts and a child one pixel wider than its parent.
fn design() -> Value {
    let mut ops = vec![
        json!({"op":"upsert_token","token":{"id":"ink","name":"Ink","type":"color","value":{"default":"#111111","themes":{"night":"#eeeeee"}}}}),
        json!({"op":"create_node","id":"page","kind":"page","parentId":null,"props":{"name":"Home"}}),
        json!({"op":"create_node","id":"frame","kind":"frame","parentId":"page","props":{"width":400,"height":420,"fill":"#ffffff"}}),
        json!({"op":"create_node","id":"night","kind":"frame","parentId":"frame","props":{"theme":"night","x":300,"y":0,"width":80.25,"height":40}}),
        json!({"op":"create_node","id":"wide","kind":"rectangle","parentId":"night","props":{"width":81.25,"height":40,"fill":{"tokenId":"ink"}}}),
        json!({"op":"create_node","id":"ghost","kind":"group","parentId":"frame","props":{"x":300,"y":60,"width":50,"height":50,"visible":false}}),
        json!({"op":"create_node","id":"ghost-text","kind":"text","parentId":"ghost","props":{"text":"Never measured, never clipped","textWrap":"nowrap","width":5,"height":5,"fontId":"font_bundled","fontSize":10,"lineHeight":12}}),
    ];
    for id in ["cut-a", "cut-b"] {
        ops.push(json!({"op":"create_node","id":id,"kind":"text","parentId":"frame","props":{"x":300,"y":120,"text":"Too long for its box","textWrap":"nowrap","width":20,"height":14,"fontId":"font_bundled","fontSize":10,"lineHeight":12}}));
    }
    for i in 0..250 {
        let (kind, props) = match i % 2 {
            0 => (
                "rectangle",
                json!({"x":0.3,"y":i%30*13,"width":33.337,"height":10,"fill":"#336699"}),
            ),
            _ => (
                "text",
                json!({"x":50,"y":i%30*13,"text":format!("Line {i} \"é\""),"width":"hug","height":"hug","fontId":"font_bundled","fontSize":10,"lineHeight":12}),
            ),
        };
        ops.push(json!({"op":"create_node","id":format!("n{i:03}"),"kind":kind,"parentId":"frame","props":props}));
    }
    Value::Array(ops)
}

/// The first answer that is not `pending`: the tests of this file share one native lane.
async fn settled(s: &Server, args: Value) -> Value {
    loop {
        let answer = s.call("inspect_layout", args.clone()).await;
        if answer["status"] != "pending" {
            return answer;
        }
    }
}

async fn start() -> (Server, String) {
    let s = Server::start().await;
    let p = s.project().await;
    assert_eq!(s.batch(&p, 0, design()).await["committedRevision"], 1);
    (s, p)
}

fn frame(p: &str, revision: u64, extra: Value) -> Value {
    let mut args = json!({"projectId":p,"revision":revision,"frameId":"frame","viewport":{"width":400,"height":420}});
    let extra = extra.as_object().unwrap().clone();
    args.as_object_mut().unwrap().extend(extra);
    args
}

/// Every page of a read that repeats `args` with the cursor of the page before.
async fn pages(s: &Server, args: Value) -> Vec<Value> {
    let mut pages: Vec<Value> = Vec::new();
    loop {
        let mut call = args.clone();
        if let Some(cursor) = pages.last().and_then(|p| p.get("nextCursor")) {
            call["cursor"] = cursor.clone();
        }
        let page = settled(s, call).await;
        assert!(page.get("error").is_none(), "{page}");
        assert_eq!(page["truncated"], json!(page.get("nextCursor").is_some()));
        pages.push(page);
        if pages.last().unwrap()["truncated"] == false {
            return pages;
        }
    }
}

fn close(shown: &Value, exact: &Value) -> bool {
    match (shown.as_f64(), exact.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() <= 0.0005 + 1e-9,
        _ => shown == exact,
    }
}

/// Checks one row against the job mode's node, value by value.
fn assert_same(page: &Value, row: &Value, node: &Value) {
    let columns = page["nodeColumns"].as_array().unwrap();
    let at = |name: &str| {
        let index = columns.iter().position(|c| c == name).unwrap();
        row.get(index)
    };
    assert_eq!(at("id"), Some(&node["id"]));
    for key in KEYS {
        assert!(
            close(at(key).unwrap(), &node["bounds"][key]),
            "{row} {node}"
        );
    }
    let empty = json!({});
    let extra = at("extra").unwrap_or(&empty);
    let theme = extra.get("effectiveTheme");
    assert_eq!(
        theme.unwrap_or(&page["effectiveTheme"]),
        &node["effectiveTheme"]
    );
    assert_eq!(extra.get("hidden"), node.get("hidden"), "{row} {node}");
    let none = json!([]);
    let lines = at("lines").unwrap_or(&none).as_array().unwrap();
    let exact = node["lines"].as_array().unwrap();
    assert_eq!(lines.len(), exact.len(), "{row}");
    for (line, exact) in lines.iter().zip(exact) {
        assert_eq!(
            page["lineColumns"],
            json!([
                "text",
                "x",
                "y",
                "width",
                "inkX",
                "inkY",
                "inkWidth",
                "inkHeight"
            ])
        );
        assert_eq!(line[0], exact["text"]);
        for (index, key) in ["x", "y", "width"].into_iter().enumerate() {
            assert!(close(&line[index + 1], &exact[key]), "{line} {exact}");
        }
        for (index, key) in KEYS.into_iter().enumerate() {
            assert!(
                close(&line[index + 4], &exact["inkBounds"][key]),
                "{line} {exact}"
            );
        }
    }
}

#[tokio::test]
async fn one_call_says_what_render_poll_and_inspect_said() {
    let (s, p) = start().await;
    let one = pages(&s, frame(&p, 1, json!({}))).await;
    let first = &one[0];
    assert_eq!(first["status"], "ready", "{first}");
    assert_eq!(first["schemaVersion"], 2);
    assert_eq!(first["provenance"]["frameId"], "frame");
    assert_eq!(first["provenance"]["viewport"]["width"], 400.0);

    // The three calls it replaces land on the same job.
    let job = s.call("render_frame", frame(&p, 1, json!({}))).await;
    assert_eq!(job["jobId"], first["jobId"]);
    assert_eq!(job["imageUrl"], first["imageUrl"]);
    assert!(first.get("image").is_none(), "{}", first["image"]);
    let by_job = json!({"projectId":p,"jobId":job["jobId"],"sceneKey":job["sceneKey"]});
    let old = pages(&s, by_job).await;
    assert_eq!((old.len(), one.len()), (2, 2));
    for (new, old) in one.iter().zip(&old) {
        let (rows, nodes) = (new["nodes"].as_array(), old["nodes"].as_array());
        assert_eq!(rows.unwrap().len(), nodes.unwrap().len());
        for (row, node) in rows.unwrap().iter().zip(nodes.unwrap()) {
            assert_same(new, row, node);
        }
        // The same diagnostics: both cut texts, not the hidden one, and their total.
        let codes = |page: &Value| -> Vec<(Value, Value, Value)> {
            let list = page["diagnostics"].as_array().unwrap();
            let key = |d: &Value| {
                (
                    d["code"].clone(),
                    d["nodeId"].clone(),
                    d["severity"].clone(),
                )
            };
            list.iter().map(key).collect()
        };
        assert_eq!(codes(new), codes(old));
        assert_eq!(codes(new).len(), 3, "{}", new["diagnostics"]);
        let summary = &new["diagnostics"][2];
        assert_eq!(
            (&summary["reportedNodes"], &summary["omittedNodes"]),
            (&json!(2), &json!(0))
        );
        let size = |page: &Value| page.to_string().len();
        println!("page: {} B as objects, {} B as rows", size(old), size(new));
        assert!(size(new) * 5 < size(old) * 2, "rows save over 60 %");
    }
    // One pixel past the parent's edge is still there after rounding.
    let row = |id: &str| {
        let rows = first["nodes"].as_array().unwrap();
        rows.iter().find(|r| r[0] == id).unwrap().clone()
    };
    let edge = |id: &str| row(id)[1].as_f64().unwrap() + row(id)[3].as_f64().unwrap();
    assert!((edge("wide") - edge("night") - 1.0).abs() < 0.002);
    assert_eq!(row("ghost")[6], json!({"hidden":true}));
    assert_eq!(row("wide")[6], json!({"effectiveTheme":"night"}));
}

#[tokio::test]
async fn fields_ids_and_paging_select_as_in_the_job_mode() {
    let (s, p) = start().await;
    let bounds = json!({"fields":["bounds"],"limit":100});
    let read = pages(&s, frame(&p, 1, bounds)).await;
    assert_eq!(read.len(), 3);
    assert_eq!(
        read[0]["nodeColumns"],
        json!(["id", "x", "y", "width", "height", "extra"])
    );
    assert!(read[0].get("lineColumns").is_none());
    let ids: Vec<_> = read
        .iter()
        .flat_map(|page| page["nodes"].as_array().unwrap())
        .map(|row| row[0].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids.len(), 257);

    let picked = json!({"nodeIds":["cut-a","n001","missing"],"fields":["lines"],"diagnosticsLimit":1,"budget":4096});
    let picked = settled(&s, frame(&p, 1, picked)).await;
    assert_eq!(picked["nodeColumns"], json!(["id", "lines", "extra"]));
    assert_eq!(picked["nodes"].as_array().unwrap().len(), 2, "{picked}");
    let items = picked["diagnostics"].as_array().unwrap();
    assert_eq!(items[0]["nodeId"], "cut-a", "{picked}");
    assert_eq!(items.len(), 2, "one item and the summary: {picked}");

    // A small budget splits pages and never drops a node or an overflow item.
    let small = json!({"budget":3072,"diagnosticsLimit":1});
    let small = pages(&s, frame(&p, 1, small)).await;
    let count: usize = small
        .iter()
        .map(|page| page["nodes"].as_array().unwrap().len())
        .sum();
    assert_eq!(count, 257);
    for page in &small {
        assert!(page.to_string().len() <= 3072);
        assert_eq!(page["diagnosticsPage"]["total"], 2);
        assert_eq!(page["diagnosticsPage"]["nextOffset"], 1);
    }
}

#[tokio::test]
async fn a_scene_is_reused_at_any_scale_and_never_across_scenes() {
    let (s, p) = start().await;
    let large = frame(&p, 1, json!({"scale":0.5}));
    let large = s.call("render_frame", large).await;
    s.wait(large["jobId"].as_str().unwrap()).await;
    // The commit's own prerender has another scale: the newest matching scene is used.
    let seen = settled(&s, frame(&p, 1, json!({}))).await;
    assert_eq!(seen["jobId"], large["jobId"]);
    assert_eq!(seen["sceneKey"], large["sceneKey"]);
    // The rows are in frame pixels, its picture is not.
    assert_eq!(seen["image"], json!({"width":200,"height":210}));
    // A frame that is all in its own theme says so once, not on every row.
    let night = json!({"frameId":"night","viewport":{"width":81,"height":40}});
    let night = settled(&s, frame(&p, 1, night)).await;
    assert_eq!(night["provenance"]["theme"], "default", "{night}");
    assert_eq!(night["effectiveTheme"], "night");
    assert_eq!(night["nodes"][1].as_array().unwrap().len(), 5, "{night}");
    for other in [
        json!({"theme":"night"}),
        json!({"state":"hover"}),
        json!({"viewport":{"width":300,"height":420}}),
    ] {
        let other = settled(&s, frame(&p, 1, other)).await;
        assert_eq!(other["status"], "ready", "{other}");
        assert_ne!(other["jobId"], large["jobId"]);
    }
}

#[tokio::test]
async fn a_cursor_survives_commits_and_the_eviction_of_its_job() {
    let (s, p) = start().await;
    let args = frame(&p, 1, json!({"limit":150}));
    let whole = pages(&s, args.clone()).await;
    let first = s.call("inspect_layout", args.clone()).await;

    // A commit in between moves every box, and 40 more renders evict the first job.
    let moved = json!([{"op":"update_node","id":"n200","props":{"x":7}},
        {"op":"create_node","id":"small","kind":"frame","parentId":"page","props":{"width":10,"height":10}}]);
    assert_eq!(s.batch(&p, 1, moved).await["committedRevision"], 2);
    for width in 1..=40 {
        let small = json!({"projectId":p,"revision":2,"frameId":"small","viewport":{"width":width,"height":1}});
        let small = settled(&s, small).await;
        assert_eq!(small["status"], "ready", "{small}");
    }
    let gone = json!({"projectId":p,"jobId":first["jobId"]});
    let gone = s.call("render_frame", gone).await;
    assert_eq!(gone["error"]["code"], "JOB_NOT_FOUND", "{gone}");

    let mut second = args.clone();
    second["cursor"] = first["nextCursor"].clone();
    let second = settled(&s, second).await;
    assert_eq!(second["revision"], 1);
    assert_eq!(second["nodes"], whole[1]["nodes"]);
    assert_eq!(second["sceneKey"], first["sceneKey"]);
    assert_ne!(second["jobId"], first["jobId"], "made again");

    // The new revision has its own bounds, and the old cursor is not one of them.
    let now = json!({"nodeIds":["n200"],"fields":["bounds"]});
    let now = settled(&s, frame(&p, 2, now)).await;
    assert_eq!(now["nodes"], json!([["n200", 7, 260, 33.344, 10]]));
    let stale = frame(&p, 2, json!({"cursor":first["nextCursor"]}));
    let stale = s.call("inspect_layout", stale).await;
    assert_eq!(stale["error"]["code"], "INVALID_CURSOR", "{stale}");
    let unknown = s.call("inspect_layout", frame(&p, 9, json!({}))).await;
    assert_eq!(unknown["error"]["code"], "REVISION_UNAVAILABLE");
    assert_eq!(unknown["error"]["currentRevision"], 2, "{unknown}");
    let missing = frame(&p, 2, json!({"frameId":"nope"}));
    let missing = s.call("inspect_layout", missing).await;
    assert_eq!(missing["error"]["code"], "INVALID_REQUEST", "{missing}");
}
