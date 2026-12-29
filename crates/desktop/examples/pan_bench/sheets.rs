//! `--sheet vector|text|rect` (Task 61): a page of six frames of 1920 × 1080 with 1,980 nodes of
//! 24 px each, so that at 100 % about one sheet of them is in view. The vectors are the 14 icons
//! of `crates/vector/fixtures` in turn; as many glyphs and rounded boxes show what they cost more.
//! `sheet_bench` draws the same sheets from scenes; here storage, layout and the app take part.
//!
//! `--sheet cards|fade|shape|soft` (Task 65): 200 cards on every sheet in place of these, as they are, each
//! fading by its `mask`, or each seen through a sibling, an opaque shape or one that fades.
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

/// Those of one card in `frame`.
fn card(kind: &str, frame: &str, i: usize) -> Vec<Value> {
    const WIDE: [usize; 2] = [88, 100];
    let id = format!("{frame}-{i}");
    let node = |name: &str, kind: &str, parent: &str, at: [usize; 4], look: Value| {
        let mut props = json!({"x":at[0],"y":at[1],"width":at[2],"height":at[3]});
        let (Value::Object(all), Value::Object(look)) = (&mut props, look) else {
            unreachable!("both are objects");
        };
        all.extend(look);
        json!({"op":"create_node","id":format!("{id}{name}"),"kind":kind,"parentId":parent,"props":props})
    };
    let fades = json!({"type":"linear","stops":[[0.3,"#000000"],[1,"#00000000"]]});
    let mut look = json!({"fill":"#dbe8ff","radius":12,"clip":true,"layout":{"mode":"free"}});
    if kind == "fade" {
        look["mask"] = fades.clone();
    }
    let place = [4 + 96 * (i % 20), 4 + 107 * (i / 20), WIDE[0], WIDE[1]];
    let mut operations = vec![node("", "frame", frame, place, look)];
    let all = [0, 0, WIDE[0], WIDE[1]];
    if let "shape" | "soft" = kind {
        let fill = if kind == "soft" {
            fades
        } else {
            json!("#000000")
        };
        let mask = json!({"fill":fill,"radius":40,"isMask":true});
        operations.push(node("-mask", "rectangle", &id, all, mask));
    }
    let sky = json!({"type":"linear","angle":120,"stops":[[0,"#ffd36b"],[1,"#1d3f8f"]]});
    operations.push(node("-sky", "rectangle", &id, all, json!({"fill":sky})));
    let text = json!({"text":"Swim lane","fontId":"font_bundled","fontSize":14,"lineHeight":20,"fill":INK});
    operations.push(node("-text", "text", &id, [10, 40, 70, 20], text));
    operations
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
        if let "cards" | "fade" | "shape" | "soft" = kind {
            operations.extend((0..200).flat_map(|i| card(kind, &frame, i)));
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
                _ => panic!("no such sheet: {kind}"),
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
