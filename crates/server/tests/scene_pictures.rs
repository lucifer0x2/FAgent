//! `GET /jobs/:id/pictures`: what of a scene the HTML preview cannot make itself (Task 65, P10), and
//! what an export of one node has of a pattern whose node is elsewhere.
#[allow(dead_code)]
mod support;
use base64::{engine::general_purpose::STANDARD, Engine};
use fagent_server::RenderBackend;
use serde_json::{json, Value};
use support::Server;

fn create(id: &str, kind: &str, parent: Option<&str>, props: Value) -> Value {
    json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props})
}

fn png(picture: &Value) -> (u32, u32, Vec<u8>) {
    let uri = picture["uri"].as_str().unwrap();
    let bytes = uri.strip_prefix("data:image/png;base64,").unwrap();
    let bytes = STANDARD.decode(bytes).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).unwrap();
    (info.width, info.height, rgba)
}

#[tokio::test]
async fn a_scene_has_the_pictures_that_a_browser_cannot_make() {
    let s = Server::configured(|config| config.render_backend = RenderBackend::Vello).await;
    let p = s.project().await;
    let at = |x: u32, look: Value| {
        let mut props = json!({"x":x,"y":0,"width":40,"height":40});
        let look = look.as_object().unwrap().clone();
        props.as_object_mut().unwrap().extend(look);
        props
    };
    let tiles = json!({"type":"pattern","nodeId":"dots","gap":4});
    let mut faint = tiles.clone();
    (faint["opacity"], faint["blendMode"]) = (json!(0.5), json!("multiply"));
    let dither = json!([{"type":"dither","size":2,"colors":["#ff0000","#0000ff"]}]);
    let hover = json!({"hover":{"fill":{"type":"noise","size":4}}});
    let ops = json!([
        create("page", "page", None, json!({})),
        create(
            "frame",
            "frame",
            Some("page"),
            json!({"width":400,"height":300,"layout":{"mode":"free"}})
        ),
        create(
            "dots",
            "rectangle",
            Some("frame"),
            at(300, json!({"fill":"#4338ca","opacity":0}))
        ),
        create(
            "a",
            "rectangle",
            Some("frame"),
            at(0, json!({"fill":["#ffffff", tiles, faint]}))
        ),
        create(
            "b",
            "rectangle",
            Some("frame"),
            at(
                50,
                json!({"fill":"#ffffff","effects":dither,"states":hover})
            )
        ),
        create(
            "c",
            "rectangle",
            Some("frame"),
            at(
                100,
                json!({"fill":"#ffffff","effects":[{"type":"blur","radius":2}]})
            )
        ),
        create(
            "line",
            "vector",
            Some("frame"),
            at(
                150,
                json!({"path":[{"d":"M2 12h20"},{"d":"M2 20h20","stroke":{"taper":[1, 1]}}],
                    "stroke":{"color":"#111111","width":4,"cap":"butt","taper":[1, 0.5]},
                    "states":{"hover":{"stroke":{"width":2}}}})
            )
        ),
    ]);
    assert_eq!(s.batch(&p, 0, "design", ops).await["committedRevision"], 1);
    let pictures = |state: &'static str| {
        let (s, p) = (&s, &p);
        async move {
            let args = json!({"projectId":p,"revision":1,"frameId":"frame","state":state,
                "viewport":{"width":400,"height":300},"waitMs":10_000,"includeScene":true});
            let job = s.call("render_frame", args).await;
            let id = job["jobId"].as_str().unwrap();
            s.wait_job(id).await;
            let get = |url: String| async move {
                let answer = s.client.get(url).send().await.unwrap();
                assert_eq!(answer.headers()["content-type"], "application/json");
                answer.json::<Value>().await.unwrap()
            };
            let job = format!("{}/api/v1/jobs/{id}", s.url);
            let of = || get(format!("{job}/pictures"));
            let first = of().await;
            assert_eq!(of().await, first);
            (get(job.clone()).await, first)
        }
    };
    let (job, found) = pictures("default").await;
    let paints = found["paints"].as_array().unwrap();
    // Named as the scene has them, but for how they blend; that is what the preview looks for.
    let nodes = job["scene"]["nodes"].as_array().unwrap();
    let a = &nodes.iter().find(|n| n["id"] == "a").unwrap()["extraFills"];
    assert_eq!(paints.len(), 2, "{found}");
    // A worker writes 4 for 4.0, which are one number to the preview.
    let own = |paint: &Value| {
        let gap = paint["gap"].as_f64();
        json!([paint["type"], paint["nodeId"], gap, paint["opacity"]])
    };
    assert_eq!(own(&paints[0]["paint"]), own(&a[0]));
    assert_eq!(own(&paints[1]["paint"]), own(&a[1]));
    assert!(paints[1]["paint"].get("blendMode").is_none());
    assert_eq!(
        paints[0]["area"],
        json!([0.0, 0.0, 44.0, 44.0]),
        "a tile and its gap"
    );
    let (width, height, rgba) = png(&paints[0]);
    assert_eq!(
        (width, height, &rgba[..4]),
        (88, 88, &[0x43, 0x38, 0xca, 255][..])
    );
    assert_eq!(png(&paints[1]).2[3], 128, "with the opacity of the paint");

    let effects = found["nodes"].as_array().unwrap();
    assert_eq!(effects.len(), 1, "a blur is a CSS filter");
    assert_eq!(effects[0]["nodeId"], "b");
    assert_eq!(
        effects[0]["area"],
        json!([50.0, 0.0, 40.0, 40.0]),
        "where the node is"
    );
    let (width, _, rgba) = png(&effects[0]);
    let middle = (40 * width as usize + 40) * 4;
    assert_eq!(
        rgba[middle..][..4],
        [0, 0, 255, 255],
        "white is the lighter one"
    );
    // The outline of a stroke that tapers, for each part.
    let line = |d: &str| json!([{"nodeId":"line","parts":[d, null]}]);
    assert_eq!(found["outlines"], line("M2 14L22 13L22 11L2 10Z"));

    let (_, found) = pictures("hover").await;
    assert_eq!(found["outlines"], line("M2 13L22 12.5L22 11.5L2 11Z"));
    let kinds: Vec<_> = found["paints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["paint"]["type"])
        .collect();
    assert_eq!(kinds, ["pattern", "pattern", "noise"]);

    let gone = format!("{}/api/v1/jobs/none/pictures", s.url);
    assert_eq!(s.client.get(gone).send().await.unwrap().status(), 404);

    // One node alone: its pattern still has its tiles, in both formats.
    let args =
        json!({"projectId":p,"nodeIds":["a"],"settings":[{"format":"png"},{"format":"svg"}]});
    let item = s.call("export_nodes", args).await["exports"][0].clone();
    assert_eq!(item["status"], "ready", "{item}");
    let fetch = |file: usize| {
        let url = item["files"][file]["url"].as_str().unwrap().to_owned();
        let get = s.client.get(url).send();
        async { get.await.unwrap().bytes().await.unwrap() }
    };
    let uri = format!("data:image/png;base64,{}", STANDARD.encode(fetch(0).await));
    let (_, _, rgba) = png(&json!({ "uri": uri }));
    // The tile, and itself multiplied over it by half.
    assert_eq!(rgba[(20 * 40 + 20) * 4..][..4], [43, 35, 181, 255]);
    let markup = String::from_utf8(fetch(1).await.to_vec()).unwrap();
    assert!(
        markup.contains("<pattern") && markup.contains("#4338ca"),
        "{markup}"
    );
}
