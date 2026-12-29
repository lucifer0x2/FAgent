//! Path data in reads (Task 61, AC 5): every form of a tree read leaves it out and says how much
//! there is, `properties:["path"]` returns it, and a design without vectors reads as before.
#[allow(dead_code)]
mod support;
use serde_json::{json, Value};
use support::Server;

const LENS: &str = "m21 21-4-4M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0";
const TICK: &str = "M20 6 9 17l-5-5";

/// A component with a vector in it, a vector of two entries in the frame, and one instance.
async fn design(s: &Server) -> String {
    let p = s.project().await;
    let entries = json!([{"d":TICK,"fill":"none"},{"d":LENS,"fill":{"tokenId":"tint"}}]);
    let source = format!(
        r##"@token ink #111827
@token tint #DBE8FF
page#library
  comp#search 24x24
    vector#lens w=fill h=fill stroke=$ink,2 path="{LENS}"
page#home
  frame#bar 390x56 row gap=8
    vector#pair stroke=$ink,2 path={entries}
    use#s1 search 16x16 lens.stroke=#2563EB
"##
    );
    let args = json!({"projectId":p,"idempotencyKey":"design","source":source});
    let made = s.call("apply_batch", args).await;
    assert_eq!(made["committedRevision"], 1, "{made}");
    p
}

fn has_path(value: &Value) -> bool {
    let text = value.to_string();
    text.contains("8 8 0 1 0") || text.contains("9 17l-5-5")
}

fn by_id<'a>(nodes: &'a Value, id: &str) -> &'a Value {
    let found = nodes.as_array().unwrap().iter().find(|n| n["id"] == id);
    found.unwrap_or_else(|| panic!("{id} in {nodes}"))
}

#[tokio::test]
async fn json_reads_give_the_size_beside_props() {
    let s = Server::start().await;
    let p = design(&s).await;
    let bytes = TICK.len() + LENS.len();
    for extra in [
        json!({}),
        json!({"compact":true}),
        json!({"instances":"expand"}),
        json!({"properties":["fill"]}),
        json!({"nodeFormat":"rows"}),
    ] {
        let mut args = json!({"projectId":p,"frameId":"bar"});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let read = s.call("get_design_context", args.clone()).await;
        assert!(!has_path(&read), "{args}: {read}");
        if extra["nodeFormat"] == "rows" {
            let rows = read["nodes"].as_array().unwrap();
            let pair = rows.iter().find(|row| row[0] == "pair").unwrap();
            assert_eq!(
                (&pair[5]["pathBytes"], &pair[5]["pathParts"]),
                (&json!(bytes), &json!(2))
            );
            continue;
        }
        let pair = by_id(&read["nodes"], "pair");
        assert_eq!(
            (&pair["pathBytes"], &pair["pathParts"]),
            (&json!(bytes), &json!(2)),
            "{args}"
        );
        let lens = match extra["instances"] == "expand" {
            true => by_id(&read["nodes"], "s1/lens"),
            false => by_id(&read["components"][0]["nodes"], "lens"),
        };
        assert_eq!(lens["pathBytes"], LENS.len(), "{args}");
        assert!(lens.get("pathParts").is_none());
        assert!(by_id(&read["nodes"], "bar").get("pathBytes").is_none());
        // Its paint is there, resolved too, and what only an entry names is among the resources.
        if extra == json!({}) {
            assert_eq!(
                pair["resolvedProps"]["stroke"],
                json!({"color":"#111827","width":2})
            );
        }
        let tokens = read["tokens"].as_array().unwrap().iter();
        let tokens: Vec<_> = tokens.map(|token| &token["id"]).collect();
        assert_eq!(tokens, ["ink", "tint"], "{args}");
    }
    let subtree = json!({"projectId":p,"nodeId":"bar"});
    let read = s.call("get_subtree", subtree.clone()).await;
    assert!(!has_path(&read), "{read}");
    assert_eq!(by_id(&read["nodes"], "pair")["pathBytes"], bytes);
    let read = s.call("get_outline", json!({"projectId":p})).await;
    assert!(!has_path(&read), "{read}");
    assert_eq!(by_id(&read["nodes"], "lens")["pathBytes"], LENS.len());

    // Asked for, it is there and its size is not.
    for (tool, scope) in [("get_design_context", "frameId"), ("get_subtree", "nodeId")] {
        let read = s
            .call(
                tool,
                json!({"projectId":p,scope:"bar","properties":["path"]}),
            )
            .await;
        let pair = by_id(&read["nodes"], "pair");
        assert_eq!(pair["props"]["path"][1]["d"], LENS, "{read}");
        assert!(pair.get("pathBytes").is_none(), "{pair}");
        if tool == "get_design_context" {
            assert_eq!(pair["resolvedProps"]["path"][1]["fill"], "#DBE8FF");
            assert_eq!(
                by_id(&read["components"][0]["nodes"], "lens")["props"]["path"],
                LENS
            );
        }
    }
    let args = json!({"projectId":p,"kinds":["vector"],"properties":["path"]});
    let found = s.call("find_nodes", args).await;
    assert_eq!(found["totalMatches"], 2, "{found}");
    assert_eq!(by_id(&found["matches"], "lens")["props"]["path"], LENS);
    let args = json!({"projectId":p,"sinceRevision":0,"includeOperations":true});
    let changes = s.call("get_changes", args).await;
    assert!(changes.to_string().contains(LENS), "{changes}");
}

#[tokio::test]
async fn ocd_reads_give_the_size_in_a_comment() {
    let s = Server::start().await;
    let p = design(&s).await;
    let bytes = TICK.len() + LENS.len();
    let args = json!({"projectId":p,"frameId":"bar","nodeFormat":"ocd"});
    let read = s.call("get_design_context", args.clone()).await;
    let expected = format!(
        "@token ink #111827\n@token tint #DBE8FF\npage#library\n  comp#search 24x24\n    vector#lens w=fill h=fill \
         stroke=$ink,2 // path=45B\npage#home\n  frame#bar 390x56 row gap=8\n    vector#pair \
         stroke=$ink,2 // path={bytes}B/2\n    use#s1 search 16x16 lens.stroke=#2563EB\n"
    );
    assert_eq!(read["source"], expected);
    let mut whole = args;
    whole["properties"] = json!(["path"]);
    let read = s.call("get_design_context", whole).await;
    let text = read["source"].as_str().unwrap();
    assert!(text.contains(&format!(
        "vector#lens w=fill h=fill stroke=$ink,2 path=\"{LENS}\"\n"
    )));
    assert!(
        text.contains(&format!("vector#pair path=[{{\"d\":\"{TICK}\"")),
        "{text}"
    );
    assert!(
        !text.contains("resolved=") && !text.contains("B/2"),
        "{text}"
    );
    let outline = s
        .call("get_outline", json!({"projectId":p,"nodeFormat":"ocd"}))
        .await;
    let text = outline["source"].as_str().unwrap();
    assert!(
        text.contains(&format!("vector#pair // path={bytes}B/2\n")),
        "{text}"
    );
}

/// A line of a read creates no node by mistake; `duplicate_subtree` copies the path data unread.
#[tokio::test]
async fn a_read_line_is_refused_and_a_duplicate_has_the_path() {
    let s = Server::start().await;
    let p = design(&s).await;
    let source = "@in bar\n  vector#copy stroke=$ink,2 // path=45B";
    let args = json!({"projectId":p,"idempotencyKey":"paste","source":source});
    let error = s.call("apply_batch", args).await["error"].clone();
    assert_eq!(
        (&error["field"], &error["line"]),
        (&json!("props.path"), &json!(2))
    );
    assert!(error["message"]
        .as_str()
        .unwrap()
        .contains("duplicate_subtree"));
    let args = json!({"projectId":p,"idempotencyKey":"copy","source":"@dup pair n-"});
    let made = s.call("apply_batch", args).await;
    assert_eq!(made["committedRevision"], 2, "{made}");
    let args = json!({"projectId":p,"ids":["pair","n-pair"],"properties":["path"]});
    let found = s.call("find_nodes", args).await;
    let paths = [0, 1].map(|i| found["matches"][i]["props"]["path"].clone());
    assert_eq!(paths[0], paths[1]);
    assert_eq!(paths[0][1]["d"], LENS);
}
