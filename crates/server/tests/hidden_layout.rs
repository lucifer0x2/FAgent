//! FB-18: `visible:false` takes no layout space, on plain nodes and through an instance
//! override, in `render_frame` scenes, `inspect_layout`, `get_design_context` viewports and
//! the native PNG (`vello_cpu`). Set `FAGENT_HIDDEN_PNG_DIR` to keep `hidden-<backend>.png`.
#[allow(dead_code)]
mod export_support;
#[allow(dead_code)]
mod native_support;
use export_support::{decode, pixel};
use fagent_server::RenderBackend;
use native_support::Server;
use serde_json::{json, Value};

const PAGE: [u8; 4] = [255, 255, 255, 255];
const BLUE: [u8; 4] = [37, 99, 235, 255];
const PURPLE: [u8; 4] = [147, 51, 234, 255];

fn item(id: &str, parent: &str, fill: &str, hidden: bool) -> Value {
    let mut props = json!({"width":24,"height":16,"fill":fill});
    if hidden {
        props["visible"] = json!(false);
    }
    json!({"op":"create_node","id":id,"kind":"rectangle","parentId":parent,"props":props})
}

/// A breadcrumb row (gap 8, padding 4) of four items with the middle two hidden, and an
/// instance of a three-item row master whose middle item an override hides.
fn design() -> Value {
    let row = |x: f32, y: f32| {
        json!({"x":x,"y":y,"width":"hug","height":"hug","fill":"#e2e8f0",
            "layout":{"mode":"row","gap":8,"padding":4}})
    };
    let mut master = row(0., 0.);
    master["component"] = json!({"name":"Row"});
    json!([
        {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
        {"op":"create_node","id":"frame","kind":"frame","parentId":"page","props":{"width":320,"height":200,"fill":"#ffffff","layout":{"mode":"free"}}},
        {"op":"create_node","id":"crumbs","kind":"frame","parentId":"frame","props":row(20., 20.)},
        item("c1", "crumbs", "#2563eb", false),
        item("c2", "crumbs", "#dc2626", true),
        item("c3", "crumbs", "#16a34a", true),
        item("c4", "crumbs", "#9333ea", false),
        {"op":"create_node","id":"master","kind":"frame","parentId":"page","props":master},
        item("a", "master", "#2563eb", false),
        item("b", "master", "#dc2626", false),
        item("c", "master", "#9333ea", false),
        {"op":"create_node","id":"inst","kind":"instance","parentId":"frame","props":{"componentId":"master","x":20,"y":100,
            "overrides":{"b":{"visible":false}}}}
    ])
}

fn by_id<'a>(nodes: &'a Value, id: &str) -> &'a Value {
    nodes
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == id)
        .unwrap_or_else(|| panic!("{id} missing"))
}

/// `[x, y, width, height]` of a bounds object; Node may write integral numbers as integers.
fn geometry(bounds: &Value) -> [f64; 4] {
    ["x", "y", "width", "height"].map(|key| bounds[key].as_f64().unwrap())
}

#[tokio::test]
async fn hidden_nodes_take_no_space_in_scenes_reads_and_pixels() {
    check(RenderBackend::Vello).await;
}

/// The Chromium export path (`layout-step` + `renderer/` Canvas2D) keeps parity.
#[tokio::test]
async fn hidden_nodes_take_no_space_on_the_chromium_path() {
    check(RenderBackend::Chromium).await;
}

async fn check(backend: RenderBackend) {
    let s = Server::start_backend(backend).await;
    let p = s.project().await;
    let committed = s.batch(&p, 0, design()).await;
    assert_eq!(committed["committedRevision"], 1, "{committed}");
    let job = s.render(&p, 1, "default").await;
    assert_eq!(job["status"], "ready", "{job}");
    let scene = &job["scene"]["nodes"];
    // Row content starts at 20 + 4; c4 follows c1 after one gap, as if c2 and c3 were absent.
    assert_eq!(
        geometry(&by_id(scene, "c4")["bounds"]),
        [56., 24., 24., 16.]
    );
    assert_eq!(
        geometry(&by_id(scene, "crumbs")["bounds"]),
        [20., 20., 64., 24.]
    );
    assert_eq!(
        geometry(&by_id(scene, "inst/c")["bounds"]),
        [56., 104., 24., 16.]
    );
    assert_eq!(
        geometry(&by_id(scene, "inst")["bounds"]),
        [20., 100., 64., 24.]
    );
    for (id, parent) in [("c2", "crumbs"), ("c3", "crumbs"), ("inst/b", "inst")] {
        let node = by_id(scene, id);
        let [x, y, ..] = geometry(&by_id(scene, parent)["bounds"]);
        assert_eq!(node["hidden"], true, "{id}");
        assert_eq!(geometry(&node["bounds"]), [x, y, 0., 0.], "{id}");
    }
    assert!(by_id(scene, "c1").get("hidden").is_none());

    let inspected = s
        .call(
            "inspect_layout",
            json!({"projectId":p,"jobId":job["jobId"],"sceneKey":job["sceneKey"],
                "nodeIds":["c2","c4","inst/b"],"fields":["bounds"]}),
        )
        .await;
    let nodes = &inspected["nodes"];
    assert_eq!(by_id(nodes, "c2")["hidden"], true, "{inspected}");
    assert_eq!(geometry(&by_id(nodes, "c2")["bounds"]), [20., 20., 0., 0.]);
    assert_eq!(by_id(nodes, "inst/b")["hidden"], true);
    assert_eq!(
        geometry(&by_id(nodes, "inst/b")["bounds"]),
        [20., 100., 0., 0.]
    );
    assert!(by_id(nodes, "c4").get("hidden").is_none());

    let args = json!({"projectId":p,"frameId":"frame","instances":"expand",
        "viewports":[{"width":320,"height":200}]});
    let first = s.call("get_design_context", args.clone()).await;
    for item in first["computed"]["viewports"].as_array().unwrap() {
        if let Some(id) = item["jobId"].as_str() {
            s.wait(id).await;
        }
    }
    let context = s.call("get_design_context", args).await;
    assert_eq!(context["computed"]["status"], "ready", "{context}");
    let hidden = &by_id(&context["nodes"], "inst/b")["computedBounds"];
    assert_eq!(hidden.as_array().unwrap().len(), 1, "{hidden}");
    assert_eq!(geometry(&hidden[0]), [20., 100., 0., 0.]);
    assert_eq!(hidden[0]["hidden"], true);
    let shown = &by_id(&context["nodes"], "c4")["computedBounds"][0];
    assert_eq!(geometry(shown), [56., 24., 24., 16.]);
    assert!(shown.get("hidden").is_none());

    let response = s
        .client
        .get(job["imageUrl"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    let bytes = response.bytes().await.unwrap();
    if let Ok(dir) = std::env::var("FAGENT_HIDDEN_PNG_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            std::path::Path::new(&dir).join(format!("hidden-{}.png", backend.name())),
            &bytes,
        )
        .unwrap();
    }
    let image = decode(&bytes);
    assert_eq!(pixel(&image, 30, 30), BLUE);
    assert_eq!(pixel(&image, 60, 30), PURPLE, "c4 sits where c2 was");
    assert_eq!(
        pixel(&image, 60, 110),
        PURPLE,
        "inst/c sits where inst/b was"
    );
    assert_eq!(pixel(&image, 100, 30), PAGE, "the row hugs the shown items");
}
