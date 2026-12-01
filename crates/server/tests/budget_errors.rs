//! FB-13/FB-49: pixel budget failures state the limit and native exports go up to 64 Mpx
//! (Task 57); FB-16/FB-48: revision failures name the latest revision. Runs on the native
//! backend, so no render worker is needed.
#[allow(dead_code)]
mod native_support;
use native_support::Server;
use serde_json::{json, Value};

/// A fixed 1440×6000 root, a hug root holding a 13,000 px tall box and a 2100×2100 node.
fn design() -> Value {
    json!([
        {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
        {"op":"create_node","id":"long","kind":"frame","parentId":"page","props":{"width":1440,"height":6000,"fill":"#ffffff"}},
        {"op":"create_node","id":"huge","kind":"rectangle","parentId":"long","props":{"width":2100,"height":2100,"fill":"#ef4444"}},
        {"op":"create_node","id":"tall","kind":"frame","parentId":"page","props":{"width":1440,"height":"hug","layout":{"mode":"column"}}},
        {"op":"create_node","id":"tower","kind":"rectangle","parentId":"tall","props":{"width":100,"height":13000,"fill":"#ef4444"}},
        {"op":"create_node","id":"mid","kind":"frame","parentId":"page","props":{"width":1440,"height":"hug","layout":{"mode":"column"}}},
        {"op":"create_node","id":"block","kind":"rectangle","parentId":"mid","props":{"width":100,"height":6000,"fill":"#ef4444"}},
    ])
}

fn render(frame: &str, width: u32, height: u32, scale: f64) -> Value {
    json!({"projectId":"","revision":1,"frameId":frame,"viewport":{"width":width,"height":height},"scale":scale})
}

async fn enqueue(s: &Server, p: &str, mut args: Value) -> Value {
    args["projectId"] = json!(p);
    s.call("render_frame", args).await
}

async fn rendered(s: &Server, p: &str, args: Value) -> Value {
    let pending = enqueue(s, p, args).await;
    assert!(pending["jobId"].is_string(), "{pending}");
    s.wait(pending["jobId"].as_str().unwrap()).await
}

#[tokio::test]
async fn render_and_export_budget_errors_state_the_numbers() {
    let s = Server::start().await;
    let p = s.project().await;
    assert_eq!(s.batch(&p, 0, design()).await["committedRevision"], 1);

    let scaled = enqueue(&s, &p, render("long", 1440, 6000, 2.0)).await;
    let error = &scaled["error"];
    assert_eq!(error["code"], "PIXEL_BUDGET", "{scaled}");
    assert_eq!(error["maxScale"], 1.36);
    assert_eq!(
        (
            error["maxPixels"].as_u64(),
            error["requestedPixels"].as_u64()
        ),
        (Some(16_000_000), Some(34_560_000))
    );
    let tall = enqueue(&s, &p, render("long", 1440, 12000, 1.0)).await;
    let message = tall["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("17,280,000") && message.contains("16,000,000"),
        "{tall}"
    );

    // A hug root that grows past the budget at scale 1 fails in layout, the same way.
    let job = rendered(&s, &p, render("tall", 1440, 800, 1.0)).await;
    assert_eq!(job["error"]["code"], "PIXEL_BUDGET", "{job}");
    assert_eq!(job["error"]["maxPixels"], 16_000_000, "{job}");
    assert_eq!(job["error"]["maxHeight"], 11_111);
    // One that fits at scale 1 but not at the requested scale fails before painting.
    let job = rendered(&s, &p, render("mid", 1440, 800, 2.0)).await;
    assert_eq!(job["error"]["code"], "PIXEL_BUDGET", "{job}");
    assert_eq!(job["error"]["maxScale"], 1.36);
    assert_eq!(job["error"]["requestedPixels"], 34_560_000);

    let export = s
        .call(
            "export_nodes",
            json!({"projectId":p,"nodeIds":["huge"],"settings":[{"scale":4}]}),
        )
        .await;
    // Task 57: a native export PNG may hold 64,000,000 px (drawn in bands above 16,000,000).
    let error = &export["exports"][0]["error"];
    assert_eq!(error["code"], "PIXEL_BUDGET", "{export}");
    assert_eq!(error["maxScale"], 3.8);
    assert_eq!(error["maxPixels"], 64_000_000);
    assert_eq!(error["requestedPixels"], 70_560_000);
}

/// Task 57 (FB-49): the 1440×6000 frame that render_frame refuses at 2x exports at 2x on the
/// native backend, drawn in bands; every row, seams included, has the expected fill.
#[tokio::test]
async fn a_frame_above_16_mpx_exports_in_bands() {
    let s = Server::start().await;
    let p = s.project().await;
    assert_eq!(s.batch(&p, 0, design()).await["committedRevision"], 1);
    let args = json!({"projectId":p,"nodeIds":["long"],"settings":[{"scale":2}]});
    let export = loop {
        let export = s.call("export_nodes", args.clone()).await;
        if export["exports"][0]["status"] != "pending" {
            break export;
        }
    };
    let file = &export["exports"][0]["files"][0];
    assert_eq!(export["exports"][0]["status"], "ready", "{export}");
    assert_eq!(
        (&file["width"], &file["height"], &file["scale"]),
        (&json!(2880), &json!(12000), &json!(2.0))
    );
    let bytes = s
        .client
        .get(file["url"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(file["bytes"], bytes.len());
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes.to_vec()))
        .read_info()
        .unwrap();
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).unwrap();
    assert_eq!((info.width, info.height), (2880, 12000));
    // The 2100 px red square covers the top 4200 device rows; the white frame the rest.
    let (red, white) = ([0xef, 0x44, 0x44, 0xff], [0xff; 4]);
    for (y, row) in rgba.chunks(2880 * 4).enumerate() {
        let expected = if y < 4200 { red } else { white };
        assert_eq!(row[..4], expected, "row {y}");
        if y >= 4200 {
            assert!(row.chunks(4).all(|px| px == white), "row {y}");
        }
    }
}

#[tokio::test]
async fn revision_errors_name_the_latest_revision() {
    let s = Server::start().await;
    let p = s.project().await;
    assert_eq!(s.batch(&p, 0, design()).await["committedRevision"], 1);
    let error_of = |value: &Value, text: &str| {
        let error = &value["error"];
        assert_eq!(error["code"], "REVISION_UNAVAILABLE", "{value}");
        assert_eq!(error["currentRevision"], 1, "{value}");
        assert_eq!(error["field"], "revision", "{value}");
        assert!(error["message"].as_str().unwrap().contains(text), "{value}");
        error.clone()
    };
    // Task 39: render_frame and reads rebuild past revisions; a revision outside the
    // window names the usable range.
    let window = |value: &Value| {
        let error = error_of(value, "revisions 0–1 can be read or rendered");
        assert_eq!(error["oldestRevision"], 0, "{value}");
    };
    let mut args = render("long", 320, 200, 1.0);
    args["revision"] = json!(2);
    window(&enqueue(&s, &p, args).await);
    window(
        &s.call(
            "get_subtree",
            json!({"projectId":p,"nodeId":"long","revision":2}),
        )
        .await,
    );
    // export_nodes and the HTTP scene routes serve the latest revision only.
    let check = |value: &Value| {
        error_of(
            value,
            "only the latest revision (1) can be read or rendered by this tool",
        );
    };
    check(
        &s.call(
            "export_nodes",
            json!({"projectId":p,"nodeIds":["huge"],"revision":0}),
        )
        .await,
    );
    check(
        &s.get(&format!(
            "/api/v1/projects/{p}/scenes?pageId=page&revision=0"
        ))
        .await,
    );
}
