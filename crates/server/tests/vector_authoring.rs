//! Vectors (Task 61) over MCP: every mistake with its field, node, operation and source line, and
//! nothing written; a theme and a state in the pictures of `render_frame`, and a preview.
#[allow(dead_code)]
mod export_support;
#[allow(dead_code)]
mod native_support;
use export_support::{decode, pixel};
use native_support::Server;
use serde_json::{json, Value};

const SEARCH: &str = "m21 21-4-4M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0";
/// What each of the sources below stands in: `icon` is on line 4.
const FRAME: &str = "@token ink #111827 night=#EEF2FF\npage#home\n  frame#bar 320x200\n";

async fn source(s: &Server, project: &str, revision: u64, text: &str) -> Value {
    let args = json!({"projectId":project,"expectedRevision":revision,
        "idempotencyKey":format!("k{revision}"),"source":text});
    s.call("apply_batch", args).await
}

#[tokio::test]
async fn a_mistake_names_field_node_operation_and_line_and_writes_nothing() {
    let s = Server::start().await;
    let p = s.project().await;
    let number = "expected a number or a command (M L H V C S Q T A Z)";
    let long = format!("path=\"M0 0{}\"", "h1".repeat(10_238));
    let start = "Path data must start with M or m";
    let required = "A vector requires path. Tree reads leave it out: copy the node with \
                    duplicate_subtree, or read it with properties:[\"path\"]";
    let entries = |last: Value| {
        let entries = json!([{"d":"M0 0h5"},{"d":"M0 0v5"},last]);
        format!("stroke=$ink path={entries}")
    };
    let cases = [
        (
            "path=\"M0 0L5 5#junk\"".to_owned(),
            "props.path",
            format!("Path data is invalid at character 9 ('#'): {number}"),
        ),
        ("path=\"\"".into(), "props.path", start.into()),
        ("path=\"5 5\"".into(), "props.path", start.into()),
        // As a line of a tree read is pasted.
        (
            "stroke=$ink,2 // path=45B".into(),
            "props.path",
            required.into(),
        ),
        (
            long,
            "props.path",
            "Path data has 20480 bytes; a vector takes 16384. Simplify it, or import the picture \
             as a PNG"
                .into(),
        ),
        (
            entries(json!({"d":"L5 5"})),
            "props.path[2].d",
            start.into(),
        ),
        (
            entries(json!({"d":"M0 0h5","stroke":{"color":"red"}})),
            "props.path[2].stroke.color",
            "Stroke color must be one #RGB, #RGBA, #RRGGBB or #RRGGBBAA, a color token or a solid \
             fill style"
                .into(),
        ),
        (
            format!("stroke=$ink,2,inside path=\"{SEARCH}\""),
            "props.stroke.align",
            "A vector's stroke is centered on its path; use color, width, cap, join and dash"
                .into(),
        ),
        (
            format!("viewBox=24,0 path=\"{SEARCH}\""),
            "props.viewBox",
            "viewBox takes [width, height] or [x, y, width, height]; width and height must be \
             greater than 0"
                .into(),
        ),
    ];
    for (line, field, message) in cases {
        let text = format!("{FRAME}    vector#icon {line}");
        let error = source(&s, &p, 0, &text).await["error"].clone();
        assert_eq!(error["code"], "VALIDATION_FAILED", "{error}");
        assert_eq!(
            (&error["field"], &error["message"]),
            (&json!(field), &json!(message))
        );
        assert_eq!(error["nodeId"], "icon", "{error}");
        assert_eq!((&error["opIndex"], &error["line"]), (&json!(3), &json!(4)));
        assert!(error.to_string().len() < 1200, "{error}");
    }
    // A page shows only frames.
    let text = format!("{FRAME}  vector#icon path=\"{SEARCH}\"");
    let error = source(&s, &p, 0, &text).await["error"].clone();
    assert_eq!(error["field"], "parentId", "{error}");
    assert_eq!(
        error["message"],
        "A page shows only frames; put the vector in a frame, for example frame#icons"
    );
    assert_eq!(
        (&error["nodeId"], &error["line"]),
        (&json!("icon"), &json!(4))
    );
    let outline = s.call("get_outline", json!({"projectId":p})).await;
    assert_eq!(
        (&outline["revision"], &outline["nodes"]),
        (&json!(0), &json!([]))
    );
}

/// A path without its quotes breaks into words; none of them comes back whole.
#[tokio::test]
async fn an_unquoted_path_is_not_repeated() {
    let s = Server::start().await;
    let p = s.project().await;
    let word = format!("8,8{}", "a8,8,0,1,0,16,0".repeat(200));
    let text = format!("{FRAME}    vector#icon path=M3 {word}");
    let error = source(&s, &p, 0, &text).await["error"].clone();
    assert_eq!(
        (&error["code"], &error["line"]),
        (&json!("SOURCE_PARSE_FAILED"), &json!(4))
    );
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains(&word[..40]) && !message.contains(&word[..41]),
        "{message}"
    );
    // One word needs none: its commas are part of the path.
    let text = format!("{FRAME}    vector#icon path=M3,3h9v5Z viewBox=0,0,48,24");
    let made = source(&s, &p, 0, &text).await;
    assert_eq!(made["committedRevision"], 1, "{made}");
    let args = json!({"projectId":p,"ids":["icon"],"properties":["path","viewBox"]});
    let found = s.call("find_nodes", args).await;
    let props = &found["matches"][0]["props"];
    assert_eq!(*props, json!({"path":"M3,3h9v5Z","viewBox":[0,0,48,24]}));
}

fn node<'a>(job: &'a Value, id: &str) -> &'a Value {
    let nodes = job["scene"]["nodes"].as_array().unwrap();
    nodes.iter().find(|n| n["id"] == id).unwrap()
}

async fn picture(s: &Server, url: &str) -> (u32, u32, Vec<u8>) {
    let response = s.client.get(url).send().await.unwrap();
    decode(&response.bytes().await.unwrap())
}

/// AC 2 and 3: a token that one entry names follows the theme, and a state's color keeps the
/// width of the resting stroke.
#[tokio::test]
async fn themes_and_states_repaint_a_vector() {
    let s = Server::start().await;
    let p = s.project().await;
    // Two bars across 240 × 120 px: the upper one filled by an entry, the lower one a stroke.
    let text = r##"@token ink #112233 night=#aabbcc
page#home
  frame#frame 320x200 free fill=#ffffff
    vector#bars 240x120 x=0 y=0 viewBox=24,12 stroke=#ff0000,2 path=[{"d":"M0 1h24v2H0z","fill":{"tokenId":"ink"},"stroke":"none"},{"d":"M0 9h24"}] states={"hover":{"stroke":{"color":"#0000ff"}}}
"##;
    let made = source(&s, &p, 0, text).await;
    assert_eq!(made["committedRevision"], 1, "{made}");
    let mut upper = Vec::new();
    for theme in ["default", "night"] {
        let args = json!({"projectId":p,"revision":1,"frameId":"frame","theme":theme,"waitMs":10_000,
            "viewport":{"width":320,"height":200}});
        let job = s.call("render_frame", args).await;
        assert_eq!(job["status"], "ready", "{job}");
        let image = picture(&s, job["imageUrl"].as_str().unwrap()).await;
        upper.push(pixel(&image, 100, 20));
        assert_eq!(pixel(&image, 100, 90), [255, 0, 0, 255], "{theme}");
    }
    assert_eq!(upper, [[0x11, 0x22, 0x33, 255], [0xaa, 0xbb, 0xcc, 255]]);

    // The token is in use there: it cannot become a number.
    let error = source(&s, &p, 1, "@token ink 4").await["error"].clone();
    assert_eq!(error["field"], "props.path[0].fill", "{error}");
    assert_eq!(
        error["message"],
        "Token type does not match this property, which takes a color token"
    );
    assert_eq!(error["nodeId"], "bars", "{error}");

    // 2 units of 10 px each: 81 to 99 are inside the stroke, at rest and hovered.
    let hover = s.render(&p, 1, "hover").await;
    let stroke = &node(&hover, "bars")["vector"]["stroke"];
    assert_eq!(
        (&stroke["color"], &stroke["width"]),
        (&json!("#0000ff"), &json!(2.0))
    );
    let image = picture(&s, hover["imageUrl"].as_str().unwrap()).await;
    for y in [81, 90, 98] {
        assert_eq!(pixel(&image, 100, y), [0, 0, 255, 255], "{y}");
    }
    let args = json!({"projectId":p,"frameId":"frame","statesMode":"resolved"});
    let context = s.call("get_design_context", args).await;
    let bars = &context["nodes"][1];
    let whole = json!({"color":"#0000ff","width":2});
    assert_eq!(bars["resolvedStates"], json!({"hover":{"stroke":whole}}));
    assert_eq!(bars["resolvedProps"]["states"]["hover"]["stroke"], whole);
    // What was written stays.
    assert_eq!(
        bars["props"]["states"],
        json!({"hover":{"stroke":{"color":"#0000ff"}}})
    );
}
