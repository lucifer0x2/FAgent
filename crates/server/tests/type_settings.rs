//! Features, axes and decorations from an MCP commit to its reads, pictures and files: the authored
//! values in a design context, the refusal of an axis that the font lacks, and what a render says.
#[allow(dead_code)]
mod native_support;
use native_support::Server;
use serde_json::{json, Value};

fn text(id: &str, y: u32, props: Value) -> Value {
    let mut all = json!({"text":"Typography 1,204","fontId":"font_bundled","fontSize":20,
        "lineHeight":28,"x":10,"y":y,"width":"hug","height":28,"textWrap":"nowrap"});
    let props = props.as_object().unwrap().clone();
    all.as_object_mut().unwrap().extend(props);
    json!({"op":"create_node","id":id,"kind":"text","parentId":"frame","props":all})
}

fn design() -> Value {
    let narrow =
        json!({"fontVariations":{"wdth":{"tokenId":"narrow"}},"fontFeatures":{"tnum":1,"ss19":1}});
    let wavy = json!({"line":"underline","style":"wavy","color":"#ff0000","skipInk":true});
    json!([
        {"op":"upsert_token","token":{"id":"narrow","name":"Narrow","type":"number","value":62.5}},
        {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
        {"op":"create_node","id":"frame","kind":"frame","parentId":"page",
            "props":{"width":320,"height":200,"fill":"#ffffff"}},
        text("plain", 10, json!({})),
        text("narrow", 50, narrow),
        text("lined", 90, json!({"textDecoration":wavy})),
    ])
}

fn node<'a>(nodes: &'a Value, id: &str) -> &'a Value {
    let mut nodes = nodes.as_array().unwrap().iter();
    nodes.find(|node| node["id"] == id).unwrap()
}

#[tokio::test]
async fn settings_reach_the_scene_the_files_and_the_context() {
    let s = Server::start().await;
    let p = s.project().await;
    let done = s.batch(&p, 0, design()).await;
    assert_eq!(done["committedRevision"], 1, "{done}");

    let job = s.render(&p, 1, "default").await;
    assert!(job.get("error").is_none(), "{job}");
    let nodes = &job["scene"]["nodes"];
    let width = |id: &str| node(nodes, id)["bounds"]["width"].as_f64().unwrap();
    assert!(width("narrow") < 0.85 * width("plain"), "{nodes}");
    assert_eq!(
        node(nodes, "narrow")["fontVariations"],
        json!({"wdth":62.5})
    );
    assert!(node(nodes, "plain").get("fontFeatures").is_none());
    let lined = node(nodes, "lined");
    let red =
        json!({"line":"underline","offset":1.0,"thickness":2.0,"style":"wavy","color":"#ff0000"});
    assert_eq!(lined["decoration"], red);
    // The y and the p twice each, and the g, less where two are neighbors.
    let gaps = lined["lines"][0]["gaps"].as_array().unwrap();
    assert!((3..=6).contains(&gaps.len()), "{gaps:?}");
    // A feature that the font lacks is said, and nothing else is wrong.
    let said = job["scene"]["diagnostics"].as_array().unwrap();
    let said: Vec<_> = said.iter().filter_map(Value::as_str).collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("FONT_FEATURE_MISSING node=narrow font=font_bundled: "));
    assert!(said[0].contains("ss19"));

    let context = json!({"projectId":p,"frameId":"frame","compact":false});
    let context = s.call("get_design_context", context).await;
    let props = &node(&context["nodes"], "lined")["props"];
    let authored = json!({"line":"underline","style":"wavy","color":"#ff0000","skipInk":true});
    assert_eq!(props["textDecoration"], authored, "{context}");
    let props = &node(&context["nodes"], "narrow")["props"];
    assert_eq!(props["fontFeatures"], json!({"tnum":1,"ss19":1}));
    assert_eq!(
        props["fontVariations"],
        json!({"wdth":{"tokenId":"narrow"}})
    );

    let export = json!({"projectId":p,"nodeIds":["frame"],"settings":[{"format":"svg"}]});
    let export = s.call("export_nodes", export).await;
    let file = &export["exports"][0]["files"][0];
    assert_eq!(
        file["diagnostics"],
        json!(["SVG_TEXT_NOT_OUTLINED"]),
        "{export}"
    );
    let svg = s.client.get(file["url"].as_str().unwrap()).send().await;
    let svg = svg.unwrap().text().await.unwrap();
    assert!(svg.contains("font-variation-settings:&apos;wdth&apos; 62.5"));
    assert!(svg.contains("font-feature-settings:&apos;ss19&apos; 1,&apos;tnum&apos; 1"));
    assert!(svg.contains("fill=\"none\" stroke=\"#ff0000\" stroke-width=\"2\""));

    let fonts = s.call("list_fonts", json!({"projectId":p})).await;
    let axes = &node(&fonts["items"], "font_bundled")["axes"];
    assert_eq!(
        axes[1],
        json!({"tag":"wdth","min":62.5,"default":100.0,"max":100.0})
    );
}

#[tokio::test]
async fn an_axis_the_font_lacks_is_refused_with_those_it_has() {
    let s = Server::start().await;
    let p = s.project().await;
    s.batch(&p, 0, design()).await;
    let set = |axes: Value| json!([{"op":"update_node","id":"plain","merge":true,"props":{"fontVariations":axes}}]);
    let error = s.batch(&p, 1, set(json!({"slnt":-10}))).await["error"].clone();
    assert_eq!(error["code"], "FONT_AXIS_MISSING", "{error}");
    assert_eq!(
        error["message"],
        "Font `font_bundled` has no axis `slnt`; it has wdth 62.5..100"
    );
    assert_eq!(error["nodeId"], "plain");
    let error = s.batch(&p, 1, set(json!({"wdth":120}))).await["error"].clone();
    assert_eq!(error["code"], "VALIDATION_FAILED", "{error}");
    assert_eq!(error["field"], "fontVariations.wdth");
}
