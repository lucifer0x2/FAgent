//! `get_design_context` `nodeFormat:"ocd"` over MCP: one `source` that a batch accepts, its
//! pages and cursors; and the smaller forms of `get_outline` and `find_nodes`. What each line and comment says is pinned against the object form in
//! `src/reads/tree_ocd/tests.rs`.
#[allow(dead_code)]
mod support;
use serde_json::{json, Value};
use support::Server;

const DESIGN: &str = r##"@token ink #111827 night=#EEF2FF
@style body font=font_bundled size=14/20 fill=$ink
page#library
  comp#input name=Input 336x44 row p=0,12 align=center r=8
    text#ph .body "Placeholder"
page#home
  frame#card w=400 h=hug col p=32 gap=16
    text#title .body "Sign in"
    use#email input ph="Email"
  frame#other 100x100
"##;

async fn project(s: &Server, slug: &str, source: &str) -> String {
    let created = s
        .call("create_project", json!({"slug":slug,"name":slug}))
        .await;
    let p = created["projectId"].as_str().unwrap().to_owned();
    let result = s
        .call(
            "apply_batch",
            json!({"projectId":p,"expectedRevision":0,"idempotencyKey":"design","source":source}),
        )
        .await;
    assert_eq!(result["committedRevision"], 1, "{result}\n{source}");
    p
}

async fn pages(s: &Server, mut args: Value) -> Vec<Value> {
    let mut pages = Vec::new();
    loop {
        let page = s.call("get_design_context", args.clone()).await;
        assert!(page.get("error").is_none(), "{page}");
        let next = page["nextCursor"].clone();
        pages.push(page);
        if next.is_null() {
            return pages;
        }
        args["cursor"] = next;
    }
}

fn source(pages: &[Value]) -> String {
    pages
        .iter()
        .map(|p| p["source"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn a_frame_read_as_ocd_can_be_written_to_another_project() {
    let s = Server::start().await;
    let first = project(&s, "first", DESIGN).await;
    let args = json!({"projectId":first,"frameId":"card","nodeFormat":"ocd"});
    let read = pages(&s, args.clone()).await;
    assert_eq!(read.len(), 1);
    let page = &read[0];
    assert_eq!(page["nodeFormat"], "ocd-v1");
    for replaced in ["nodes", "components", "tokens", "styles", "assets", "notes"] {
        assert!(page.get(replaced).is_none(), "{replaced}: {page}");
    }
    assert_eq!(page["fonts"][0]["id"], "font_bundled");
    assert_eq!(
        (&page["theme"], &page["revision"]),
        (&json!("default"), &json!(1))
    );
    let text = source(&read);
    assert!(
        text.starts_with("@token ink #111827 night=#EEF2FF\n@style body "),
        "{text}"
    );
    assert!(
        text.contains("\n    text#title .body w=fill h=hug \"Sign in\"\n"),
        "{text}"
    );
    assert!(!text.contains("other"), "{text}");

    let second = project(&s, "second", &text).await;
    for (tool, scope) in [("get_subtree", "nodeId"), ("get_design_context", "frameId")] {
        for id in ["card", "input"] {
            let read = |p: &str| s.call(tool, json!({"projectId":p,scope:id}));
            let (mut a, mut b) = (read(&first).await, read(&second).await);
            for value in [&mut a, &mut b] {
                value["projectId"] = Value::Null;
            }
            assert_eq!(a, b, "{tool} {id}");
        }
    }
    // So can its pages, joined as they came, `@in` lines included.
    for limit in 1..6 {
        let mut paged = args.clone();
        paged["limit"] = json!(limit);
        let joined = source(&pages(&s, paged).await);
        let copy = project(&s, &format!("pages-{limit}"), &joined).await;
        let read = json!({"projectId":copy,"frameId":"card","nodeFormat":"ocd"});
        assert_eq!(source(&pages(&s, read).await), text, "{joined}");
    }
    // An earlier revision reads the same way.
    let edit = json!([{"op":"update_node","id":"title","props":{"text":"Changed"}}]);
    s.batch(&first, 1, "edit", edit).await;
    let mut past = args;
    past["revision"] = json!(1);
    assert_eq!(source(&pages(&s, past).await), text);
}

#[tokio::test]
async fn pages_end_at_the_budget_or_an_explicit_limit_and_copy_the_frame_one_by_one() {
    let s = Server::start().await;
    let rows: String = (0..300)
        .map(|i| format!("    group#g{i} row\n      rect#r{i} 8x8 fill=$ink\n"))
        .collect();
    let design = DESIGN.replace("  frame#other", &format!("{rows}  frame#other"));
    // 606 operations: two batches.
    let (head, tail) = design.split_at(design.find("    group#g150").unwrap());
    let p = project(&s, "paged", head).await;
    let tail = tail.replace("  frame#other 100x100\n", "");
    let tail: String = tail.lines().map(|l| format!("{}\n", &l[2..])).collect();
    let more = json!({"projectId":p,"expectedRevision":1,"idempotencyKey":"more","source":format!("@in card\n{tail}")});
    let more = s.call("apply_batch", more).await;
    assert_eq!(more["committedRevision"], 2, "{more}");

    let args = json!({"projectId":p,"frameId":"card","nodeFormat":"ocd"});
    let whole = pages(&s, args.clone()).await;
    assert_eq!(whole.len(), 1, "no node limit unless one is asked for");
    for extra in [json!({"budget":4096}), json!({"limit":50})] {
        let mut paged = args.clone();
        paged
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let paged = pages(&s, paged).await;
        assert!(paged.len() > 2, "{}", paged.len());
        for page in &paged[1..] {
            let text = page["source"].as_str().unwrap();
            // Nothing above it on the page: the first line names the parent.
            assert!(
                text.starts_with("@in ") || text.starts_with("page#"),
                "{text}"
            );
            assert!(serde_json::to_vec(page).unwrap().len() <= 4096 || extra["budget"].is_null());
        }
        // Together they are over the operations of one batch: each page is one.
        let slug = format!("copy-{}", paged.len());
        let copy = s
            .call("create_project", json!({"slug":slug,"name":slug}))
            .await;
        let copy = copy["projectId"].as_str().unwrap().to_owned();
        let texts = paged.iter().map(|p| p["source"].as_str().unwrap());
        for (revision, text) in texts.filter(|text| !text.is_empty()).enumerate() {
            let batch = json!({"projectId":copy,"expectedRevision":revision,"idempotencyKey":format!("page-{revision}"),"source":text});
            let result = s.call("apply_batch", batch).await;
            assert_eq!(
                result["committedRevision"],
                revision + 1,
                "{result}\n{text}"
            );
        }
        let read = json!({"projectId":copy,"frameId":"card","nodeFormat":"ocd"});
        assert_eq!(source(&pages(&s, read).await), source(&whole));
    }
}

#[tokio::test]
async fn the_cursor_binds_the_format_and_a_subtree_does_not_take_it() {
    let s = Server::start().await;
    let p = project(&s, "cursor", DESIGN).await;
    let args = json!({"projectId":p,"frameId":"card","nodeFormat":"ocd","limit":2});
    let first = s.call("get_design_context", args.clone()).await;
    let mut next = args;
    next["cursor"] = first["nextCursor"].clone();
    assert!(next["cursor"].is_string(), "{first}");
    let second = s.call("get_design_context", next.clone()).await;
    // The form is always compact, so saying so continues the same read.
    next["compact"] = json!(true);
    assert_eq!(s.call("get_design_context", next.clone()).await, second);
    next["nodeFormat"] = json!("rows");
    let error = s.call("get_design_context", next).await["error"].clone();
    assert_eq!(
        (&error["code"], &error["field"]),
        (&json!("INVALID_CURSOR"), &json!("nodeFormat"))
    );
    let args = json!({"projectId":p,"nodeId":"card","nodeFormat":"ocd"});
    let error = s.call("get_subtree", args).await["error"].clone();
    assert_eq!(error["code"], "INVALID_REQUEST");
}

/// To name the fonts of a read its texts are resolved, whatever they are filled with.
#[tokio::test]
async fn a_text_filled_with_an_image_is_read_in_every_form() {
    const PNG: &str =     "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aX1sAAAAASUVORK5CYII=";
    let s = Server::start().await;
    let p = project(&s, "photo", DESIGN).await;
    let args = json!({"projectId":p,"expectedRevision":1,"idempotencyKey":"photo","mediaType":"image/png","base64":PNG});
    let asset = s.call("import_asset", args).await["asset"]["id"].clone();
    let fill = json!([{"op":"update_node","id":"title","merge":true,
        "props":{"fill":{"type":"image","assetId":asset}}}]);
    assert_eq!(s.batch(&p, 2, "fill", fill).await["committedRevision"], 3);
    for more in [
        json!({}),
        json!({"compact":true}),
        json!({"compact":false}),
        json!({"nodeFormat":"ocd"}),
    ] {
        let mut args = json!({"projectId":p,"frameId":"card"});
        let more = more.as_object().unwrap().clone();
        args.as_object_mut().unwrap().extend(more);
        let read = s.call("get_design_context", args.clone()).await;
        assert!(read.get("error").is_none(), "{args}: {read}");
        assert!(read.to_string().contains(asset.as_str().unwrap()), "{read}");
    }
}

/// A style may be made of a color that is one as well.
#[tokio::test]
async fn a_compact_read_has_the_styles_and_tokens_behind_a_style() {
    let s = Server::start().await;
    let p = project(&s, "grain", DESIGN).await;
    let fill = |id: &str, value: Value| json!({"op":"upsert_style","style":{"id":id,"name":id,"kind":"fill","value":value}});
    let ops = json!([
        {"op":"upsert_token","token":{"id":"dust","name":"Dust","type":"color","value":"#c0ffee"}},
        fill("dusty", json!({"tokenId":"dust"})),
        fill("grain", json!({"type":"noise","colors":[{"styleId":"dusty"}]})),
        {"op":"update_node","id":"card","merge":true,"props":{"fill":{"styleId":"grain"}}},
    ]);
    assert_eq!(s.batch(&p, 1, "grain", ops).await["committedRevision"], 2);
    let args = json!({"projectId":p,"frameId":"card","compact":true});
    let read = s.call("get_design_context", args).await;
    for (list, id) in [("styles", "grain"), ("styles", "dusty"), ("tokens", "dust")] {
        let items = read[list].as_array().unwrap();
        assert!(items.iter().any(|item| item["id"] == id), "{id}: {read}");
    }
}

#[tokio::test]
async fn an_outline_reads_as_lines_from_the_whole_project_down() {
    let s = Server::start().await;
    let p = project(&s, "outline", DESIGN).await;
    let args = json!({"projectId":p,"nodeFormat":"ocd","properties":["width"]});
    let page = s.call("get_outline", args).await;
    assert_eq!(page["nodeFormat"], "ocd-v1", "{page}");
    assert_eq!(
        page["source"],
        "page#library\n  frame#input w=336\n    text#ph w=hug\npage#home\n  frame#card w=400\n    text#title w=fill\n    use#email input ph=\"Email\" // childCount=1\n  frame#other w=100\n"
    );
    let args = json!({"projectId":p,"nodeId":"home","depth":1,"nodeFormat":"ocd"});
    let page = s.call("get_outline", args).await;
    let text = "page#home\n  frame#card // omittedChildren=2\n  frame#other\n";
    assert_eq!(page["source"], text, "{page}");
}

#[tokio::test]
async fn find_nodes_can_share_the_ancestors_of_a_page() {
    let s = Server::start().await;
    let p = project(&s, "find", DESIGN).await;
    let args = json!({"projectId":p,"kinds":["text"],"paths":"shared"});
    let page = s.call("find_nodes", args).await;
    assert_eq!(page["matchedOn"], json!(["kind"]), "{page}");
    assert_eq!(
        page["ancestors"],
        json!({"library":{"kind":"page"},"input":{"kind":"frame","parentId":"library"},
            "home":{"kind":"page"},"card":{"kind":"frame","parentId":"home"}})
    );
    assert_eq!(page["matches"][1]["parentId"], "card");
    assert!(page["matches"][1].get("path").is_none());
    let bad = json!({"projectId":p,"kinds":["text"],"paths":"none"});
    assert_eq!(
        s.call("find_nodes", bad).await["error"]["code"],
        "INVALID_REQUEST"
    );
}
