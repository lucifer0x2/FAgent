//! `--sheet vector|text|rect` (Task 61): a page of six frames of 1920 × 1080 with 1,980 nodes of
//! 24 px each, so that at 100 % about one sheet of them is in view. The vectors are the 14 icons
//! of `crates/vector/fixtures` in turn; as many glyphs and rounded boxes show what they cost more.
//! `sheet_bench` draws the same sheets from scenes; here storage, layout and the app take part.
//!
//! `--sheet hole|joined|taper` (Task 65): 200 shapes of 88 px on every sheet, joined by a fill rule or
//! by layers, or tapered lines.
use serde_json::{json, Value};

const SIZE: (usize, usize) = (1920, 1080);
const COLUMNS: usize = 60;
const NODES: usize = COLUMNS * 33;
const SHEETS: usize = 6;
const INK: &str = "#17324d";
const GLYPHS: [&str; 14] = [
    "&", "@", "%", "8", "$", "#", "Q", "R", "g", "S", "B", "?", "a", "W",
];

/// The properties of each icon but its place.
fn icons() -> Vec<Value> {
    let icons = include_str!("../../../vector/fixtures/icons.json");
    let icons: Vec<Value> = serde_json::from_str(icons).expect("icons");
    let vector = |icon: &Value| {
        let parts = Some(&icon["parts"]).filter(|parts| parts.is_array());
        let mut own = json!({"viewBox":icon["viewBox"],"path":parts.unwrap_or(&icon["d"])});
        if icon["fillRule"].is_string() {
            own["fillRule"] = icon["fillRule"].clone();
        }
        match icon["strokeWidth"].as_f64() {
            None => own["fill"] = json!(INK),
            Some(width) => own["stroke"] = json!({"color":INK,"width":width}),
        }
        own
    };
    icons.iter().map(vector).collect()
}

/// One of 200 shapes in `frame`, when `kind` is one of those.
fn shape(kind: &str, frame: &str, i: usize) -> Option<Value> {
    const DISC: &str = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z";
    let less = |d: &str| json!({"fill":INK,"path":[{"d":DISC},{"d":d,"op":"subtract"}]});
    let mut props = match kind {
        "hole" => less("M8 8h8v8h-8z"),
        "joined" => less("M12 1L18.5 21L1.5 8.5h21L5.5 21z"),
        "taper" => json!({"path":"M2 14C6 2 10 2 12 12S18 22 22 10",
            "stroke":{"color":INK,"width":4,"taper":[1, 0]}}),
        _ => return None,
    };
    (props["x"], props["y"]) = (json!(4 + 96 * (i % 20)), json!(4 + 107 * (i / 20)));
    (props["width"], props["height"]) = (json!(88), json!(88));
    let id = format!("{frame}-{i}");
    Some(json!({"op":"create_node","id":id,"kind":"vector","parentId":frame,"props":props}))
}

/// The operations that make the frames of `kind` on the page `home`.
pub fn operations(kind: &str) -> Vec<Value> {
    let icons = icons();
    let mut operations = Vec::new();
    for sheet in 0..SHEETS {
        let frame = format!("screen-{sheet}");
        operations.push(
            json!({"op":"create_node","id":frame,"kind":"frame","parentId":"home",
            "props":{"name":format!("Sheet {}", sheet + 1),"width":SIZE.0,"height":SIZE.1,
                "fill":"#ffffff","layout":{"mode":"free"}}}),
        );
        if shape(kind, &frame, 0).is_some() {
            operations.extend((0..200).filter_map(|i| shape(kind, &frame, i)));
            continue;
        }
        for i in 0..NODES {
            // Neighbours differ.
            let turn = i * 5 % icons.len();
            let (kind, mut props) = match kind {
                "vector" => ("vector", icons[turn].clone()),
                "text" => (
                    "text",
                    json!({"text":GLYPHS[turn],"fontId":"font_bundled","fontSize":24,
                        "lineHeight":24,"fill":INK}),
                ),
                "rect" => ("rectangle", json!({"fill":INK,"radius":6})),
                _ => panic!("--sheet takes vector, text, rect, hole, joined or taper"),
            };
            (props["x"], props["y"]) =
                (json!(4 + 32 * (i % COLUMNS)), json!(4 + 32 * (i / COLUMNS)));
            (props["width"], props["height"]) = (json!(24), json!(24));
            operations.push(
                json!({"op":"create_node","id":format!("{frame}-{i}"),"kind":kind,
                "parentId":frame,"props":props}),
            );
        }
    }
    operations
}
