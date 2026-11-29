//! FB-44: a `shadow` in an interaction state paints through `render_frame {state}` (native
//! compute, `vello_cpu` PNG). A state list replaces the resting list and `[]` clears it.
//! Set `FAGENT_STATE_PNG_DIR` to keep `default.png` and `focus.png` for a visual check.
#[allow(dead_code)]
mod export_support;
#[allow(dead_code)]
mod native_support;
use export_support::{decode, pixel};
use native_support::Server;
use serde_json::{json, Value};

const PAGE: [u8; 4] = [241, 245, 249, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const RED: [u8; 4] = [255, 0, 0, 255];

/// A light frame with a white button that gains a hard focus shadow, a card whose resting
/// shadow a focus `[]` clears, and an instance whose override replaces the master's shadow.
fn design() -> Value {
    let ring = json!([{"y":8,"blur":0,"spread":0,"color":"#000000"}]);
    json!([
        {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
        {"op":"create_node","id":"frame","kind":"frame","parentId":"page","props":{"width":320,"height":200,"fill":"#f1f5f9","layout":{"mode":"free"}}},
        {"op":"create_node","id":"button","kind":"frame","parentId":"frame","props":{"x":20,"y":20,"width":120,"height":60,"fill":"#ffffff","states":{"focus":{"shadow":ring}}}},
        {"op":"create_node","id":"card","kind":"rectangle","parentId":"frame","props":{"x":180,"y":20,"width":60,"height":40,"fill":"#e0e7ff","shadow":ring,"states":{"focus":{"shadow":[]}}}},
        {"op":"create_node","id":"master","kind":"frame","parentId":"page","props":{"component":{"name":"Chip"},"x":400,"width":80,"height":40,"fill":"#ffffff","layout":{"mode":"free"}}},
        {"op":"create_node","id":"dot","kind":"rectangle","parentId":"master","props":{"x":10,"y":10,"width":40,"height":10,"fill":"#e0e7ff","states":{"focus":{"shadow":ring}}}},
        {"op":"create_node","id":"chip","kind":"instance","parentId":"frame","props":{"componentId":"master","x":20,"y":120,
            "overrides":{"dot":{"states":{"focus":{"shadow":[{"y":6,"color":"#ff0000"}]}}}}}}
    ])
}

fn node<'a>(job: &'a Value, id: &str) -> &'a Value {
    job["scene"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == id)
        .unwrap()
}

async fn png(s: &Server, job: &Value, name: &str) -> (u32, u32, Vec<u8>) {
    let response = s
        .client
        .get(job["imageUrl"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(response.headers()["content-type"], "image/png");
    let bytes = response.bytes().await.unwrap();
    if let Ok(dir) = std::env::var("FAGENT_STATE_PNG_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            std::path::Path::new(&dir).join(format!("{name}.png")),
            &bytes,
        )
        .unwrap();
    }
    decode(&bytes)
}

#[tokio::test]
async fn focus_state_shadow_renders_replaces_and_clears_without_moving_bounds() {
    let s = Server::start().await;
    let p = s.project().await;
    let committed = s.batch(&p, 0, design()).await;
    assert_eq!(committed["committedRevision"], 1, "{committed}");
    let default = s.render(&p, 1, "default").await;
    let focus = s.render(&p, 1, "focus").await;
    for job in [&default, &focus] {
        assert_eq!(job["status"], "ready", "{job}");
    }
    assert_eq!(
        node(&focus, "button")["shadow"],
        json!([{"x":0.,"y":8.,"blur":0.,"spread":0.,"color":"#000000","inset":false}])
    );
    assert!(node(&default, "button").get("shadow").is_none());
    assert!(node(&focus, "card").get("shadow").is_none());
    assert_eq!(node(&focus, "chip/dot")["shadow"][0]["color"], "#ff0000");
    for id in ["button", "card", "chip", "chip/dot"] {
        assert_eq!(node(&focus, id)["bounds"], node(&default, id)["bounds"]);
    }
    let resting = png(&s, &default, "default").await;
    let focused = png(&s, &focus, "focus").await;
    // Just below the button (bottom edge y=80), the card (y=60) and the chip dot (y=140).
    assert_eq!(pixel(&resting, 80, 84), PAGE);
    assert_eq!(pixel(&focused, 80, 84), BLACK);
    assert_eq!(pixel(&resting, 210, 64), BLACK);
    assert_eq!(pixel(&focused, 210, 64), PAGE);
    assert_eq!(pixel(&resting, 60, 143), [255, 255, 255, 255]);
    assert_eq!(pixel(&focused, 60, 143), RED);
}
