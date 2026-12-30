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

/// The line of a curved text is measured as if it were straight, and not drawn there. Whoever reads its
/// place is told where it is.
#[tokio::test]
async fn whoever_reads_the_lines_of_a_curved_text_is_told_of_its_path() {
    let s = Server::start().await;
    let p = s.project().await;
    let arc = json!({"text":"Round and round","fontSize":18,"lineHeight":24,"width":200,"height":100,
        "textAlign":"center","textPath":{"path":"M20 100A80 80 0 0 1 180 100"}});
    let mut ops = design();
    let mut on_arc = text("round", 0, arc);
    on_arc["parentId"] = json!("badge");
    ops.as_array_mut().unwrap().extend([
        json!({"op":"create_node","id":"badge","kind":"frame","parentId":"page",
            "props":{"component":{"name":"Badge"},"width":200,"height":120}}),
        on_arc,
        json!({"op":"create_node","id":"use","kind":"instance","parentId":"frame",
            "props":{"componentId":"badge","x":0,"y":0}}),
    ]);
    let done = s.batch(&p, 0, ops).await;
    assert_eq!(done["committedRevision"], 1, "{done}");

    let viewport = json!({"width":320,"height":200});
    let ask = json!({"projectId":p,"revision":1,"frameId":"frame","viewport":viewport});
    let rows = s.call("inspect_layout", ask).await;
    let row = |id: &str| {
        let mut rows = rows["nodes"].as_array().unwrap().iter();
        rows.find(|row| row[0] == id).unwrap().as_array().unwrap()
    };
    let along = &row("use/round")[6]["textPath"];
    // Half of what is left of 80π px, and the arc from its top at 20 to its ends at 100.
    let long = row("use/round")[5][0][3].as_f64().unwrap();
    let offset = along["offset"].as_f64().unwrap();
    let rest = 80.0 * std::f64::consts::PI - long;
    assert!((offset - rest / 2.0).abs() < 0.1, "{along}");
    assert_eq!(
        along["bounds"],
        json!({"x":20,"y":20,"width":160,"height":80})
    );
    assert_eq!(row("plain").len(), 6, "nothing is added to a straight one");

    let ask = |fields: Value| json!({"projectId":p,"jobId":rows["jobId"],"sceneKey":rows["sceneKey"],"fields":fields});
    let whole = s
        .call("inspect_layout", ask(json!(["bounds", "lines"])))
        .await;
    let of_job = node(&whole["nodes"], "use/round");
    let same = json!({"x":20.0,"y":20.0,"width":160.0,"height":80.0});
    assert_eq!(of_job["textPath"]["bounds"], same);
    assert!((of_job["textPath"]["offset"].as_f64().unwrap() - offset).abs() < 1e-3);
    assert_eq!(of_job["textPath"].as_object().unwrap().len(), 2);
    assert!(node(&whole["nodes"], "plain").get("textPath").is_none());
    let boxes = s.call("inspect_layout", ask(json!(["bounds"]))).await;
    assert!(node(&boxes["nodes"], "use/round").get("textPath").is_none());

    let context = json!({"projectId":p,"frameId":"frame","viewports":[viewport],"waitMs":10_000});
    let context = s.call("get_design_context", context).await;
    let child = &node(&context["nodes"], "use")["computed"]["children"]["use/round"];
    assert_eq!(
        child["lines"][0][0]["textPath"], of_job["textPath"],
        "{child}"
    );
}

/// Whatever a commit takes is laid out and painted: one odd text must not cost its whole frame.
#[tokio::test]
async fn what_a_commit_takes_is_painted() {
    let path = |d: &str| json!({"path":d});
    let within = |d: &str, view: Value| json!({"path":d,"viewBox":view});
    let along = |more: Value| {
        let mut all = json!({"width":200,"height":100,"textPath":path("M0 50h100")});
        let more = more.as_object().unwrap().clone();
        all.as_object_mut().unwrap().extend(more);
        all
    };
    let line = |line: &str, more: Value| {
        let mut look = json!({"line":line});
        let more = more.as_object().unwrap().clone();
        look.as_object_mut().unwrap().extend(more);
        json!({"textDecoration":look})
    };
    let mut odd = vec![
        ("a break", along(json!({"text":"a\nb"})), false),
        ("the old break", along(json!({"text":"a\rb"})), false),
        ("both", along(json!({"text":"a\r\nb"})), false),
        (
            "a tiny view",
            along(json!({"textPath":within("M0 0h100", json!([1e-37, 1e-37]))})),
            false,
        ),
        (
            "a far view",
            along(json!({"textPath":within("M0 0h9", json!([9e4, 0, 1e-3, 1e-3]))})),
            false,
        ),
        (
            "a small view",
            along(json!({"textPath":within("M0 0h100", json!([1e-3, 1e-3]))})),
            true,
        ),
        (
            "a flat view",
            along(json!({"textPath":within("M0 0h100", json!([100, 1e-37]))})),
            true,
        ),
        (
            "a large view",
            along(json!({"textPath":within("M0 0h1e-9", json!([1e5, 1e5]))})),
            true,
        ),
        (
            "no height",
            along(json!({"height":0,"textPath":within("M0 0h100", json!([100, 9]))})),
            true,
        ),
        ("no box", along(json!({"width":"0%","height":0})), true),
        ("no text", along(json!({"text":""})), true),
        ("spaces", along(json!({"text":" \t\u{b}\u{c} "})), true),
        (
            "separators",
            along(json!({"text":"a\u{2028}b\u{2029}c\u{85}d"})),
            true,
        ),
        (
            "marks",
            along(json!({"text":"\u{301}\u{301}e\u{301}","letterSpacing":-1000})),
            true,
        ),
        (
            "far apart",
            along(json!({"letterSpacing":1000,"textAlign":"right"})),
            true,
        ),
        (
            "all of it free",
            along(json!({"textPath":{"path":"M0 50h100","start":1}})),
            true,
        ),
        (
            "a short path",
            along(json!({"textPath":path("M0 50h1e-30")})),
            true,
        ),
        (
            "a long path",
            along(json!({"textPath":path("M-1e5-1e5L1e5 1e5")})),
            true,
        ),
        (
            "cusps",
            along(json!({"textPath":path("M0 50C100 50 0 50 100 50Q0 50 0 50z")})),
            true,
        ),
        (
            "large letters",
            along(json!({"fontSize":10000,"lineHeight":1})),
            true,
        ),
        (
            "large letters that ligate",
            along(json!({"text":"office","letterSpacing":3,"fontFeatures":{"liga":1}})),
            true,
        ),
        (
            "tags",
            json!({"fontFeatures":{"    ":1,"'\"\\<":255,"tnum":0}}),
            true,
        ),
        (
            "as thin as it gets",
            line("underline", json!({"thickness":0,"style":"wavy"})),
            true,
        ),
        (
            "no letters",
            {
                let mut all = line("underline", json!({"style":"dotted","skipInk":true}));
                all["text"] = json!("");
                all
            },
            true,
        ),
        (
            "no width",
            {
                let mut all = line("underline", json!({"style":"wavy","skipInk":true}));
                all["letterSpacing"] = json!(-1000);
                all
            },
            true,
        ),
        (
            "clear",
            line("line-through", json!({"color":"#0000","thickness":1000})),
            true,
        ),
        (
            "small letters",
            {
                let mut all = line("line-through", json!({"style":"dashed"}));
                all["fontSize"] = json!(1);
                all
            },
            true,
        ),
    ];
    for style in ["solid", "double", "dotted", "dashed", "wavy"] {
        for (thickness, offset) in [(1e-6, 1000), (0.3, 2), (1000.0, -1000)] {
            let look = json!({"style":style,"thickness":thickness,"offset":offset,"skipInk":true});
            odd.push((style, line("underline", look), true));
        }
    }
    let s = Server::start().await;
    let p = s.project().await;
    s.batch(
        &p,
        0,
        json!([{"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}}]),
    )
    .await;
    let mut revision = 1;
    for (i, (name, props, is_taken)) in odd.into_iter().enumerate() {
        let frame = format!("frame{i}");
        let mut words = text(&format!("text{i}"), 10, props);
        words["parentId"] = json!(frame);
        let done = s
            .batch(
                &p,
                revision,
                json!([{"op":"create_node","id":frame,"kind":"frame","parentId":"page",
                    "props":{"width":320,"height":200,"fill":"#ffffff"}}, words]),
            )
            .await;
        assert_eq!(done.get("error").is_none(), is_taken, "{name}: {done}");
        if !is_taken {
            assert_eq!(done["error"]["code"], "VALIDATION_FAILED", "{name}: {done}");
            continue;
        }
        revision += 1;
        let export = json!({"projectId":p,"nodeIds":[frame],"settings":[{},{"format":"svg"}]});
        let export = s.call("export_nodes", export).await;
        assert_eq!(export["exports"][0]["status"], "ready", "{name}: {export}");
    }
}
