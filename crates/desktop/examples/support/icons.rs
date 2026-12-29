//! A project of icons: components in a frame of their own, a button that uses one, and a screen
//! with an outline icon, one in two colors, and instances.
use super::{node, text};
use fagent_storage::{BatchRequest, Storage};
use serde_json::json;

const SEARCH: &str = "m21 21-4-4M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0";

pub fn icons(storage: &Storage) {
    let project = storage.create_project("icons", "Icon set").unwrap();
    let token = |id: &str, name: &str, value: &str| json!({"op":"upsert_token","token":{"id":id,"name":name,"type":"color","value":value}});
    let color = |id: &str| json!({"tokenId":id});
    let row = json!({"mode":"row","padding":[12, 16],"gap":12,"align":"center"});
    let column = json!({"mode":"column","padding":24,"gap":20});
    let button = json!({"componentId":"button","overrides":{
        "button-icon":{"stroke":{"color":"#fde68a","width":3}},
        "button-label":{"text":"Find a seat"}}});
    let operations = [
        token("ink", "Ink", "#17324d"),
        token("accent", "Accent", "#2563eb"),
        node("home", "page", None, json!({"name":"Home"})),
        node("library", "page", None, json!({"name":"Library"})),
        node(
            "icons",
            "frame",
            Some("library"),
            json!({"name":"Icons","width":320,"height":96,"fill":"#ffffff","layout":row}),
        ),
        node(
            "search",
            "vector",
            Some("icons"),
            json!({"component":{"name":"Search"},"width":32,"path":SEARCH,
                "stroke":{"color":color("ink"),"width":2}}),
        ),
        node(
            "button",
            "frame",
            Some("library"),
            json!({"component":{"name":"Button"},"width":220,"height":"hug","radius":12,
                "fill":color("accent"),"layout":row}),
        ),
        node(
            "button-icon",
            "instance",
            Some("button"),
            json!({"name":"Icon","componentId":"search","width":20,
                "stroke":{"color":"#ffffff"}}),
        ),
        text("button-label", "button", "Search", 16, "#ffffff"),
        node(
            "screen",
            "frame",
            Some("home"),
            json!({"name":"Screen","width":342,"height":"hug","radius":24,"fill":"#fafbf6",
                "layout":column}),
        ),
        text("title", "screen", "Icons", 24, "#17324d"),
        node(
            "seal",
            "vector",
            Some("screen"),
            json!({"name":"Seal","width":72,"viewBox":[0,0,100,100],"path":seal(),
                "fillRule":"evenodd","stroke":{"color":color("ink"),"width":2.5,
                    "cap":"butt","join":"miter","dash":[6, 3]},"fill":"none"}),
        ),
        node(
            "flag",
            "vector",
            Some("screen"),
            json!({"name":"Flag","width":72,"fill":color("ink"),"path":[
                {"d":"M4 2h2v20H4z"},
                {"d":"M6 3h14l-4 5 4 5H6z","fill":"#f97316"},
                {"d":"M6 13h14l-4-5H6z","fill":"#7c2d12","opacity":0.35},
                {"d":"M9 8a2 2 0 1 0 4 0 2 2 0 1 0-4 0","fill":"#fde68a",
                    "stroke":{"color":color("accent"),"width":1}},
                {"d":"M2 22h8","stroke":{"color":color("accent"),"width":1.5,"cap":"butt"}}
            ]}),
        ),
        node(
            "find",
            "instance",
            Some("screen"),
            json!({"name":"Find","componentId":"search","width":48,
                "stroke":{"color":color("accent")},
                "states":{"hover":{"stroke":{"color":"#f97316"}}}}),
        ),
        node("submit", "instance", Some("screen"), button),
        // What the server makes of a file of Google's icons: 960 units, shown at 24.
        node(
            "bookmark",
            "vector",
            Some("screen"),
            json!({"name":"Bookmark","width":24,"height":24,"viewBox":[0, -960, 960, 960],
                "path":"M200-120v-720h560v720L480-280 200-120Z","fill":color("accent")}),
        ),
    ];
    let request: BatchRequest = serde_json::from_value(json!({
        "projectId":project.id(),"idempotencyKey":"seed","operations":operations
    }))
    .unwrap();
    project.apply_batch(request).unwrap();
}

/// A wavy ring of 48 teeth around a hole: path data that is longer than what the inspector
/// shows of it.
fn seal() -> String {
    let teeth = (0..96).map(|tooth| {
        let (sin, cos) = (std::f64::consts::PI * f64::from(tooth) / 48.0).sin_cos();
        let radius = if tooth % 2 == 0 { 46.0 } else { 41.0 };
        format!("{:.1} {:.1}", 50.0 + radius * cos, 50.0 + radius * sin)
    });
    let teeth: Vec<_> = teeth.collect();
    format!(
        "M{}ZM30 50a20 20 0 1 0 40 0 20 20 0 1 0-40 0Z",
        teeth.join("L")
    )
}
