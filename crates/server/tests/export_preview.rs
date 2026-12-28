//! `export_nodes` `preview`: one image of the ready nodes in the same MCP result, on the native
//! backend, with the exports themselves untouched.
mod export_support;
#[allow(dead_code)]
mod native_support;
use base64::{engine::general_purpose::STANDARD, Engine};
use export_support::{decode, design, pixel};
use fagent_server::ExportRetention;
use native_support::{native, Server};
use serde_json::{json, Value};

const RED: [u8; 4] = [239, 68, 68, 255];
const BLUE: [u8; 4] = [37, 99, 235, 255];
/// Where nothing is drawn.
const GRAY: [u8; 4] = [128, 128, 128, 255];

async fn start() -> (Server, String) {
    let s = Server::start().await;
    let p = s.project().await;
    assert_eq!(s.batch(&p, 0, design()).await["committedRevision"], 1);
    (s, p)
}

fn arguments(project: &str, extra: Value) -> Value {
    let mut args = json!({"projectId":project});
    let fields = extra.as_object().unwrap().clone();
    args.as_object_mut().unwrap().extend(fields);
    args
}

/// The export once no node is pending: a debug build shares one slow native lane between the
/// tests of this file.
async fn settled(s: &Server, args: Value) -> Value {
    loop {
        let result = s.result("export_nodes", args.clone()).await;
        let exports = result["structuredContent"]["exports"].as_array();
        if !exports.is_some_and(|e| e.iter().any(|e| e["status"] == "pending")) {
            return result;
        }
    }
}

/// The structured result, after checking that the text block repeats it, and the decoded image.
fn parts(result: &Value) -> (Value, Option<(u32, u32, Vec<u8>)>) {
    assert_eq!(result["isError"], false, "{result}");
    let value = result["structuredContent"].clone();
    let blocks = result["content"].as_array().unwrap();
    assert_eq!(blocks[0]["type"], "text");
    let text: Value = serde_json::from_str(blocks[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text, value);
    let image = blocks.get(1).map(|block| {
        assert_eq!(block["type"], "image");
        assert_eq!(block["mimeType"], "image/png");
        let data = block["data"].as_str().unwrap();
        assert!(!text.to_string().contains(&data[..40]));
        let png = STANDARD.decode(data).unwrap();
        assert!(png.len() <= 2 * 1024 * 1024);
        decode(&png)
    });
    assert!(blocks.len() <= 2);
    (value, image)
}

#[tokio::test]
async fn a_preview_adds_one_image_and_leaves_the_exports_unchanged() {
    let (s, p) = start().await;
    let plain = arguments(
        &p,
        json!({"nodeIds":["box","inner"],"settings":[{"scale":2}]}),
    );
    let mut asked = plain.clone();
    asked["preview"] = json!(256);

    // The first call makes the jobs and previews them at once; the others reuse them.
    let first = settled(&s, asked.clone()).await;
    let without = s.result("export_nodes", plain).await;
    let again = s.result("export_nodes", asked).await;
    assert_eq!(first, again);

    let (value, none) = parts(&without);
    assert!(none.is_none());
    let keys: Vec<&String> = value.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["exports", "projectId", "revision"]);
    let (mut previewed, image) = parts(&first);
    let about = previewed
        .as_object_mut()
        .unwrap()
        .remove("preview")
        .unwrap();
    assert_eq!(previewed, value);
    // Byte for byte: the text block is the same JSON apart from the added field.
    let text = |r: &Value| r["content"][0]["text"].as_str().unwrap().to_owned();
    let added = format!(",\"preview\":{about}");
    assert_eq!(text(&first).replacen(&added, "", 1), text(&without));

    // 40 and 60 design pixels at 2x with a gap of 4, in request order.
    assert_eq!(
        about,
        json!({"width":204,"height":120,"scale":2.0,"nodeIds":["box","inner"],"warnings":{"total":0,"items":[]}})
    );
    let image = image.unwrap();
    assert_eq!((image.0, image.1), (204, 120));
    assert_eq!(pixel(&image, 40, 40), RED);
    assert_eq!(pixel(&image, 0, 0), GRAY, "the rounded corner");
    assert_eq!(pixel(&image, 82, 40), GRAY, "the gap");
    assert_eq!(pixel(&image, 40, 100), GRAY, "below the shorter node");
    assert_eq!(pixel(&image, 84, 0), BLUE);
    assert_eq!(pixel(&image, 203, 119), BLUE);
}

#[tokio::test]
async fn the_longest_edge_is_reduced_to_the_preview_and_never_enlarged() {
    let (s, p) = start().await;
    let call = |nodes: Value, settings: Value, preview: u32| {
        let extra = json!({"nodeIds":nodes,"settings":settings,"preview":preview});
        settled(&s, arguments(&p, extra))
    };
    let (value, image) = parts(&call(json!(["frame"]), json!([{"scale":4}]), 256).await);
    assert_eq!(
        value["preview"],
        json!({"width":256,"height":160,"scale":0.8,"nodeIds":["frame"],"warnings":{"total":0,"items":[]}})
    );
    let image = image.unwrap();
    assert_eq!((image.0, image.1), (256, 160));
    // The box covers design pixels 10–50, so 8–40 here; the frame is white around it.
    assert_eq!(pixel(&image, 24, 24), RED);
    assert_eq!(pixel(&image, 4, 4), [255; 4]);
    assert_eq!(pixel(&image, 44, 24), [255; 4]);

    let (value, _) = parts(&call(json!(["frame"]), json!([{"scale":1}]), 2048).await);
    assert_eq!(value["preview"]["width"], 320);
    assert_eq!(value["preview"]["scale"], 1.0);
}

#[tokio::test]
async fn failed_and_svg_only_nodes_are_left_out_and_nothing_ready_means_no_image() {
    let (s, p) = start().await;
    let marked =
        json!([{"op":"update_node","id":"label","props":{"exportSettings":[{"format":"svg"}]}}]);
    assert_eq!(s.batch(&p, 1, marked).await["committedRevision"], 2);
    let call = |nodes: Value| {
        let extra = json!({"nodeIds":nodes,"preview":512});
        settled(&s, arguments(&p, extra))
    };
    let mixed = json!(["page", "inner", "missing", "label", "thin", "box"]);
    let (value, image) = parts(&call(mixed).await);
    assert_eq!(value["exports"].as_array().unwrap().len(), 6);
    assert_eq!(value["exports"][3]["status"], "ready");
    assert_eq!(value["preview"]["nodeIds"], json!(["inner", "box"]));
    let image = image.unwrap();
    assert_eq!((image.0, image.1), (108, 60));
    assert_eq!(pixel(&image, 0, 0), BLUE);
    assert_eq!(pixel(&image, 88, 20), RED);

    let (value, image) = parts(&call(json!(["missing", "thin", "label"])).await);
    assert!(image.is_none());
    assert!(value.get("preview").is_none(), "{value}");
}

#[tokio::test]
async fn a_node_whose_files_were_evicted_is_left_out() {
    // One byte of budget keeps only the newest export, so the second evicts the first.
    let s = Server::configured(native(), |config| {
        config.export_files = ExportRetention {
            max_bytes: 1,
            ..Default::default()
        }
    })
    .await;
    let p = s.project().await;
    assert_eq!(s.batch(&p, 0, design()).await["committedRevision"], 1);
    let args = arguments(&p, json!({"nodeIds":["box","inner"],"preview":256}));
    let (value, image) = parts(&settled(&s, args).await);
    assert_eq!(value["preview"]["nodeIds"], json!(["inner"]));
    let image = image.unwrap();
    assert_eq!((image.0, image.1), (60, 60));
    assert_eq!(pixel(&image, 30, 30), BLUE);
}

#[tokio::test]
async fn pending_nodes_are_left_out_until_the_repeated_call() {
    let (s, p) = start().await;
    let extra = json!({"nodeIds":["frame"],"settings":[{"scale":4}],"waitMs":0,"preview":256});
    let args = arguments(&p, extra);
    let mut result = s.result("export_nodes", args.clone()).await;
    let mut calls = 1;
    loop {
        let (value, image) = parts(&result);
        let ready = value["exports"][0]["status"] == "ready";
        assert_eq!(image.is_some(), ready, "{value}");
        assert_eq!(value.get("preview").is_some(), ready, "{value}");
        if ready {
            break;
        }
        assert_eq!(value["exports"][0]["status"], "pending");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        result = s.result("export_nodes", args.clone()).await;
        calls += 1;
    }
    assert!(calls > 1, "waitMs 0 returned a finished 4x export");
}

#[tokio::test]
async fn preview_is_bounded_and_only_for_mcp() {
    let (s, p) = start().await;
    for bad in [
        json!(255),
        json!(2049),
        json!(512.5),
        json!("512"),
        json!(null),
        json!(true),
    ] {
        let extra = json!({"nodeIds":["box"],"preview":bad});
        let result = s.result("export_nodes", arguments(&p, extra)).await;
        assert_eq!(result["isError"], true, "{bad}");
        let error = &result["structuredContent"]["error"];
        assert_eq!(error["field"], "preview", "{result}");
    }
    let response = s
        .client
        .post(format!("{}/api/v1/projects/{p}/exports", s.url))
        .json(&json!({"nodeIds":["box"],"preview":512}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 400);
    let error = response.json::<Value>().await.unwrap()["error"].clone();
    assert_eq!(error["code"], "INVALID_REQUEST");
    assert!(
        error["message"].as_str().unwrap().contains("MCP"),
        "{error}"
    );
}
