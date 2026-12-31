//! `--sheet vector|text|rect` (Task 61): a page of six frames of 1920 × 1080 with 1,980 nodes of
//! 24 px each, so that at 100 % about one sheet of them is in view. The vectors are the 14 icons
//! of `crates/vector/fixtures` in turn; as many glyphs and rounded boxes show what they cost more.
//! `sheet_bench` draws the same sheets from scenes; here storage, layout and the app take part.
//!
//! `--sheet cards|fade|shape|soft` (Task 65): 200 cards on every sheet in place of these, as they are, each
//! fading by its `mask`, or each seen through a sibling, an opaque shape or one that fades.
//!
//! `--sheet hole|joined|taper|curve` (Task 65): 200 shapes of 88 px on every sheet, joined by a fill rule or
//! by layers, tapered lines, or as many words along an arc.
//!
//! `--sheet wallet`: one phone screen with the shadows of a glass design, around and in cards, a bar
//! and round buttons. The bar is in the middle, to be looked at from very near.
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

/// One of 200 shapes or words in `frame`, when `kind` is one of those.
fn shape(kind: &str, frame: &str, i: usize) -> Option<Value> {
    const DISC: &str = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z";
    let less = |d: &str| json!({"fill":INK,"path":[{"d":DISC},{"d":d,"op":"subtract"}]});
    let mut props = match kind {
        "hole" => less("M8 8h8v8h-8z"),
        "joined" => less("M12 1L18.5 21L1.5 8.5h21L5.5 21z"),
        "taper" => json!({"path":"M2 14C6 2 10 2 12 12S18 22 22 10",
            "stroke":{"color":INK,"width":4,"taper":[1, 0]}}),
        "curve" => json!({"text":"Swim lane","fontId":"font_bundled","fontSize":16,"lineHeight":20,
            "fill":INK,"textAlign":"center","textPath":{"path":"M4 80A40 40 0 0 1 84 80"}}),
        _ => return None,
    };
    (props["x"], props["y"]) = (json!(4 + 96 * (i % 20)), json!(4 + 107 * (i / 20)));
    (props["width"], props["height"]) = (json!(88), json!(88));
    let node = if kind == "curve" { "text" } else { "vector" };
    let id = format!("{frame}-{i}");
    Some(json!({"op":"create_node","id":id,"kind":node,"parentId":frame,"props":props}))
}

/// A phone screen with a bar of round buttons over cards; the button in the middle is dark.
fn wallet() -> Vec<Value> {
    let node = |id: &str, kind: &str, parent: &str, at: [i32; 4], look: Value| {
        let mut props = json!({"x":at[0],"y":at[1],"width":at[2],"height":at[3]});
        let (Value::Object(all), Value::Object(look)) = (&mut props, look) else {
            unreachable!("both are objects");
        };
        all.extend(look);
        json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props})
    };
    let glow = |blur: u32| json!({"blur":blur,"color":"#ffffffb0","inset":true});
    let sky = json!({"type":"linear","angle":120,"stops":[[0,"#8fe3e0"],[1,"#b0a8ee"]]});
    let glass = json!([{"type":"backdrop-blur","radius":12}]);
    let screen =
        json!({"name":"Wallet","fill":sky,"radius":40,"clip":true,"layout":{"mode":"free"}});
    let mut operations = vec![node("screen-0", "frame", "home", [0, 0, 390, 844], screen)];
    for i in 0..18 {
        let id = format!("card-{i}");
        let at = [16 + 124 * (i % 3), 30 + 134 * (i / 3), 110, 118];
        let look = json!({"fill":"#ffffff80","radius":24,"cornerSmoothing":0.6,"layout":{"mode":"free"},
            "stroke":{"color":"#ffffffc0","width":1},
            "shadow":[{"y":4,"blur":12,"color":"#1d243330"},glow(8)]});
        operations.push(node(&id, "frame", "screen-0", at, look));
        let flag = json!({"fill":"#d22630","radius":12,"cornerSmoothing":0.6});
        operations.push(node(
            &format!("{id}-flag"),
            "rectangle",
            &id,
            [12, 12, 36, 36],
            flag,
        ));
        let price = json!({"text":"1,240","fontId":"font_bundled","fontSize":18,"lineHeight":24,"fill":INK});
        operations.push(node(
            &format!("{id}-price"),
            "text",
            &id,
            [12, 70, 90, 24],
            price,
        ));
    }
    let bar = json!({"fill":"#ffffff66","radius":38,"effects":glass,"layout":{"mode":"free"},
        "stroke":{"color":"#ffffffd0","width":1.5},
        "shadow":[{"y":8,"blur":24,"color":"#1d243340"},glow(16)]});
    operations.push(node("bar", "frame", "screen-0", [16, 384, 358, 76], bar));
    let ring = json!({"type":"conic","stops":[[0,"#f7b7dc"],[0.3,"#ffee00"],[0.6,"#b5ebeb"],[1,"#f7b7dc"]]});
    for i in 0..5 {
        let id = format!("button-{i}");
        let dark = i == 2;
        let mut look = json!({"fill":if dark { "#05040a" } else { "#faf8fc" },"radius":26,
            "layout":{"mode":"free"},"shadow":[{"y":4,"blur":20,"color":"#1d243366"}]});
        if dark {
            look["stroke"] = json!({"color":ring,"width":2});
        }
        operations.push(node(&id, "frame", "bar", [14 + 70 * i, 12, 52, 52], look));
        let mut icon = icons()[i as usize].clone();
        icon["fill"] = json!(if dark { "#b5ebeb" } else { INK });
        operations.push(node(
            &format!("{id}-icon"),
            "vector",
            &id,
            [14, 14, 24, 24],
            icon,
        ));
    }
    operations
}

/// The operations that make the frames of `kind` on the page `home`.
pub fn operations(kind: &str) -> Vec<Value> {
    if kind == "wallet" {
        return wallet();
    }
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
