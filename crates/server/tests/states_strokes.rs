//! FB-44 (Task 55): a stroke list paints every entry through `render_frame` (native compute,
//! `vello_cpu` PNG); a state stroke replaces all resting entries and `[]` clears them; an
//! instance override list replaces the master stroke.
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
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// A box with a 1 px inside border and a 2 px outside ring, focused to one blue stroke; a
/// second box whose focus `[]` clears both; an instance whose override paints a blue list.
fn design() -> Value {
    let pair = json!([{"color":"#000000","width":1},
        {"color":"#ff0000","width":2,"align":"outside"}]);
    json!([
        {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{}},
        {"op":"create_node","id":"frame","kind":"frame","parentId":"page","props":{"width":320,"height":200,"fill":"#f1f5f9","layout":{"mode":"free"}}},
        {"op":"create_node","id":"a","kind":"frame","parentId":"frame","props":{"x":20,"y":20,"width":40,"height":40,"stroke":pair,
            "states":{"focus":{"stroke":{"color":"#0000ff","width":2}}}}},
        {"op":"create_node","id":"b","kind":"rectangle","parentId":"frame","props":{"x":100,"y":20,"width":40,"height":40,"stroke":pair,
            "states":{"focus":{"stroke":[]}}}},
        {"op":"create_node","id":"master","kind":"frame","parentId":"page","props":{"component":{"name":"Chip"},"x":400,"width":40,"height":40,"stroke":{"color":"#000000"}}},
        {"op":"create_node","id":"chip","kind":"instance","parentId":"frame","props":{"componentId":"master","x":180,"y":20,
            "stroke":[{"color":"#0000ff","width":1},{"color":"#0000ff","width":2,"align":"outside"}]}}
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

async fn png(s: &Server, job: &Value) -> (u32, u32, Vec<u8>) {
    let response = s
        .client
        .get(job["imageUrl"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    decode(&response.bytes().await.unwrap())
}

#[tokio::test]
async fn stroke_lists_paint_every_entry_and_states_replace_them_whole() {
    let s = Server::start().await;
    let p = s.project().await;
    let committed = s.batch(&p, 0, design()).await;
    assert_eq!(committed["committedRevision"], 1, "{committed}");
    let default = s.render(&p, 1, "default").await;
    let focus = s.render(&p, 1, "focus").await;
    for job in [&default, &focus] {
        assert_eq!(job["status"], "ready", "{job}");
    }
    assert_eq!(node(&default, "a")["extraStrokes"][0]["align"], "outside");
    assert!(node(&focus, "a").get("extraStrokes").is_none());
    assert!(node(&focus, "b").get("stroke").is_none());
    assert_eq!(
        node(&default, "chip")["extraStrokes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let resting = png(&s, &default).await;
    let focused = png(&s, &focus).await;
    // Left edge of box `a` (x=20) at y=40: outside ring at x 18..20, border at x 20.
    assert_eq!(pixel(&resting, 17, 40), PAGE);
    assert_eq!(pixel(&resting, 18, 40), RED);
    assert_eq!(pixel(&resting, 19, 40), RED);
    assert_eq!(pixel(&resting, 20, 40), BLACK);
    assert_eq!(pixel(&focused, 19, 40), PAGE);
    assert_eq!(pixel(&focused, 21, 40), BLUE);
    assert_eq!(pixel(&resting, 99, 40), RED);
    assert_eq!(pixel(&focused, 99, 40), PAGE);
    assert_eq!(pixel(&focused, 100, 40), PAGE);
    assert_eq!(
        pixel(&resting, 179, 40),
        BLUE,
        "the instance's outside entry"
    );
}
