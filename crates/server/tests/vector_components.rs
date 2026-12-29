//! Icons as components of their own (Task 61, phase 3) over MCP: one scene node per instance that
//! its own keys recolor, what fails and at which line, reads without path data, an SVG file.
#[allow(dead_code)]
mod export_support;
#[allow(dead_code)]
mod native_support;
use export_support::{decode, pixel};
use native_support::Server;
use serde_json::{json, Value};

const SEARCH: &str = "m21 21-4-4M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0";

/// The example of the task under "Reuse and recoloring", with a theme and a button that has the
/// icon in it.
fn example() -> String {
    format!(
        r##"@token ink #111827
@token pri #2563EB night=#93C5FD
page#library
  frame#icons 320x72 row p=24 gap=16
    icon#search stroke=$ink,2 path="{SEARCH}"
page#home
  frame#bar 390x56 row align=center gap=12
    text#hint font=font_bundled size=14/20 "Find"
    use#s1 search
    use#s2 search 16x16 stroke=$pri
page#buttons
  comp#button 120x40 row align=center p=0,12
    use#ic search 20x20 states={{"hover":{{"stroke":{{"color":"#ff0000"}}}}}}
  frame#screen 390x200 col
    use#plain button
    use#blue button ic.stroke=$pri
"##
    )
}

async fn source(s: &Server, project: &str, revision: u64, text: &str) -> Value {
    let args = json!({"projectId":project,"expectedRevision":revision,
        "idempotencyKey":format!("k{revision}"),"source":text});
    s.call("apply_batch", args).await
}

async fn made(s: &Server) -> String {
    let p = s.project().await;
    let made = source(s, &p, 0, &example()).await;
    assert_eq!(made["committedRevision"], 1, "{made}");
    p
}

/// The finished job of `frame`, its scene included.
async fn scene(s: &Server, project: &str, frame: &str, extra: Value) -> Value {
    let mut args = json!({"projectId":project,"revision":1,"frameId":frame,
        "viewport":{"width":390,"height":200}});
    args.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let pending = s.call("render_frame", args).await;
    let job = s.wait(pending["jobId"].as_str().unwrap()).await;
    assert_eq!(job["status"], "ready", "{job}");
    job
}

/// The nodes of the scene that `id` became.
fn nodes<'a>(job: &'a Value, id: &str) -> Vec<&'a Value> {
    let below = format!("{id}/");
    let own = |n: &&Value| {
        let node = n["id"].as_str().unwrap();
        node == id || node.starts_with(&below)
    };
    let nodes = job["scene"]["nodes"].as_array().unwrap();
    nodes.iter().filter(own).collect()
}

/// AC 1: the example compiles, and `s2` is one node with the width of the icon's stroke in the
/// color of `pri`, under each theme.
#[tokio::test]
async fn an_instance_is_one_vector_in_its_own_color_and_size() {
    let s = Server::start().await;
    let p = made(&s).await;
    for (theme, color) in [("default", "#2563EB"), ("night", "#93C5FD")] {
        let job = scene(&s, &p, "bar", json!({ "theme": theme })).await;
        for (id, size, color) in [("s1", 24.0, "#111827"), ("s2", 16.0, color)] {
            let [only] = nodes(&job, id)[..] else {
                panic!("{id} is not one node: {job}");
            };
            assert_eq!(only["kind"], "vector", "{only}");
            let bounds = &only["bounds"];
            assert_eq!(
                (bounds["width"].as_f64(), bounds["height"].as_f64()),
                (Some(size), Some(size))
            );
            let stroke = &only["vector"]["stroke"];
            assert_eq!(
                (stroke["color"].as_str(), stroke["width"].as_f64()),
                (Some(color), Some(2.0))
            );
        }
    }
    // The file of an instance is the icon alone, in the instance's color.
    let args = json!({"projectId":p,"revision":1,"nodeIds":["s2"],"settings":[{"format":"svg"}]});
    let exported = s.call("export_nodes", args).await;
    let url = exported["exports"][0]["files"][0]["url"].as_str().unwrap();
    let markup = s.client.get(url).send().await.unwrap();
    let markup = markup.text().await.unwrap();
    assert_eq!(markup.matches("<svg").count(), 1, "{markup}");
    for part in ["viewBox=\"0 0 24 24\"", SEARCH] {
        assert!(markup.contains(part), "{part} in {markup}");
    }
    assert!(
        markup.to_lowercase().contains("#2563eb") && !markup.contains("#111827"),
        "{markup}"
    );
}

/// AC 3: from outside the button `ic.stroke` recolors its icon, whose hover state goes on working.
#[tokio::test]
async fn an_icon_in_a_component_is_recolored_from_outside() {
    let s = Server::start().await;
    let p = made(&s).await;
    for (state, colors) in [
        ("default", ["#111827", "#2563EB"]),
        ("hover", ["#ff0000", "#ff0000"]),
    ] {
        let job = scene(&s, &p, "screen", json!({ "state": state })).await;
        for (id, color) in ["plain/ic", "blue/ic"].into_iter().zip(colors) {
            let [icon] = nodes(&job, id)[..] else {
                panic!("{id} is not one node");
            };
            let stroke = &icon["vector"]["stroke"];
            assert_eq!(
                (stroke["color"].as_str(), stroke["width"].as_f64()),
                (Some(color), Some(2.0)),
                "{state} {id}"
            );
        }
        let url = job["imageUrl"].as_str().unwrap();
        let bytes = s.client.get(url).send().await.unwrap().bytes().await;
        let image = decode(&bytes.unwrap());
        // The left edge of the lens: 3 of 24 units into an icon of 20 px that begins at 12, and
        // 11 of 24 down from the top of the icon at 10.
        let at = |top: u32| pixel(&image, 12 + 2, top + 10 + 9);
        let hex = |[r, g, b, _]: [u8; 4]| format!("#{r:02x}{g:02x}{b:02x}");
        let seen = [hex(at(0)), hex(at(40))];
        assert_eq!(seen, colors.map(str::to_lowercase), "{state}");
    }
}

/// AC 2, 4 and 5 as an agent meets them: the field, the node, the line, and nothing written.
#[tokio::test]
async fn mistakes_with_icons_name_their_place() {
    let s = Server::start().await;
    let p = made(&s).await;
    let page = "A page shows only frames; put the vector in a frame, for example frame#icons";
    let children =
        "Instance `x` takes no children: its master `search` is a vector, which has no slots";
    let not = |key: &str| {
        format!("'{key}' does not apply to an instance of `search`, which is a vector; put the instance in a frame for that")
    };
    for (text, field, node, line, message) in [
        (
            "@in bar\n  use#x search row",
            "props.layout",
            "x",
            2,
            not("layout"),
        ),
        (
            "@in bar\n  use#x search theme=night",
            "props.theme",
            "x",
            2,
            not("theme"),
        ),
        (
            "@in bar\n  use#x search clip",
            "props.clip",
            "x",
            2,
            not("clip"),
        ),
        (
            "@in bar\n  use#x search r=4",
            "props.radius",
            "x",
            2,
            not("radius"),
        ),
        (
            "@in bar\n  use#x search shadow=[]",
            "props.shadow",
            "x",
            2,
            not("shadow"),
        ),
        ("@set s2 r=4", "props.radius", "s2", 1, not("radius")),
        ("@in home\n  use#x search", "parentId", "x", 2, page.into()),
        ("@move s2 home", "parentId", "s2", 1, page.into()),
        (
            "@in home\n  icon#x path=M0,0h9",
            "parentId",
            "x",
            2,
            page.into(),
        ),
        (
            "@in bar\n  use#x search\n    rect#y slotId=search 4x4",
            "parentId",
            "y",
            3,
            children.into(),
        ),
        (
            "@in bar\n  icon#x path=M0,0h9\n    rect#y 4x4",
            "parentId",
            "y",
            3,
            "Parent `x` of `y` is a vector; parent must be a page, frame, group or instance".into(),
        ),
    ] {
        let error = source(&s, &p, 1, text).await["error"].clone();
        assert_eq!(error["code"], "VALIDATION_FAILED", "{text}: {error}");
        assert_eq!(
            (&error["field"], &error["nodeId"], &error["message"]),
            (&json!(field), &json!(node), &json!(message)),
            "{text}"
        );
        assert_eq!(error["line"], line, "{text}: {error}");
    }
    // An icon in use stays; with its last instance it goes.
    let error = source(&s, &p, 1, "@del search").await["error"].clone();
    assert_eq!(error["code"], "COMPONENT_IN_USE", "{error}");
    assert_eq!(
        (&error["count"], &error["instanceIds"]),
        (&json!(3), &json!(["ic", "s1", "s2"]))
    );
    // `blue` patches the icon of the button, so it cannot go alone.
    let all = source(&s, &p, 1, "@del ic\n@del s1\n@del s2\n@del search").await;
    assert_eq!(all["error"]["field"], "props.overrides.ic", "{all}");
    let all = "@del blue\n@del ic\n@del s1\n@del s2\n@del search";
    let all = source(&s, &p, 1, all).await;
    assert_eq!(all["committedRevision"], 2, "{all}");
}

/// Every form of a read shows an instance of an icon without path data (AC 5 of phase 2 holds for
/// what phase 3 adds), and the definition says how much there is.
#[tokio::test]
async fn reads_of_an_instance_have_no_path_data() {
    let s = Server::start().await;
    let p = made(&s).await;
    let has_path = |value: &Value| value.to_string().contains("8 8 0 1 0");
    let bytes = SEARCH.len();
    for frame in ["bar", "screen"] {
        for format in [None, Some("rows"), Some("ocd")] {
            for extra in [
                json!({}),
                json!({"compact":true}),
                json!({"instances":"expand"}),
                json!({"statesMode":"resolved"}),
                json!({"instances":"expand","statesMode":"resolved"}),
                json!({"properties":["stroke","states"]}),
            ] {
                let mut args = json!({"projectId":p,"frameId":frame});
                if let Some(format) = format {
                    args["nodeFormat"] = json!(format);
                }
                args.as_object_mut()
                    .unwrap()
                    .extend(extra.as_object().unwrap().clone());
                let read = s.call("get_design_context", args.clone()).await;
                assert!(read.get("error").is_none(), "{args}: {read}");
                assert!(!has_path(&read), "{args}: {read}");
                let size = match format {
                    Some("ocd") => format!("path={bytes}B"),
                    _ => format!("\"pathBytes\":{bytes}"),
                };
                assert!(read.to_string().contains(&size), "{args}: {read}");
            }
        }
    }
    for tool in ["get_subtree", "get_outline"] {
        let read = s.call(tool, json!({"projectId":p,"nodeId":"s2"})).await;
        assert!(!has_path(&read), "{read}");
        assert_eq!(read["nodes"][0]["childCount"], 0, "{read}");
    }

    let args = json!({"projectId":p,"frameId":"bar","nodeFormat":"ocd","statesMode":"resolved"});
    let read = s.call("get_design_context", args).await;
    let text = read["source"].as_str().unwrap();
    for line in [
        "  icon#search stroke=$ink,2 // path=45B\n",
        "    use#s1 search\n",
        "    use#s2 search 16x16 stroke=$pri\n",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
    // Expanded, it is the vector it is drawn as, and what the icon gives is on its line.
    let args = json!({"projectId":p,"frameId":"bar","nodeFormat":"ocd","instances":"expand"});
    let read = s.call("get_design_context", args).await;
    let text = read["source"].as_str().unwrap();
    let line = "    vector#s2 16x16 stroke=$pri,2 // path=45B\n";
    assert!(text.contains(line), "{line} in {text}");
}
