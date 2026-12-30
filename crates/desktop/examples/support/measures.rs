//! A project to measure in: a screen with nodes at every kind of place in it, instances, and
//! more screens than one row of the board takes.
use super::{node, text};
use fagent_storage::{BatchRequest, Storage};
use serde_json::{json, Value};

pub fn measures(storage: &Storage) {
    let project = storage.create_project("measures", "Measures").unwrap();
    let frame = |id: &str, name: &str, width: u32, fill: &str| {
        let props = json!({"name":name,"width":width,"height":844,"radius":32,"fill":fill});
        node(id, "frame", Some("home"), props)
    };
    let part = |id: &str, kind: &str, parent: &str, at: [f64; 4], fill: &str| {
        let [x, y, width, height] = at;
        let props =
            json!({"name":id,"x":x,"y":y,"width":width,"height":height,"radius":8,"fill":fill});
        node(id, kind, Some(parent), props)
    };
    let mut operations = vec![
        node("home", "page", None, json!({"name":"Home"})),
        node("parts", "page", None, json!({"name":"Parts"})),
        node(
            "row",
            "frame",
            Some("parts"),
            json!({"name":"Row","component":{"name":"Row"},"width":294,"height":56,
                "fill":"#eef3ea","layout":{"mode":"row","padding":12,"gap":12,"align":"center"}}),
        ),
        part("dot", "rectangle", "row", [0., 0., 32., 32.], "#1f6f5c"),
        text("row-title", "row", "Delivery", 15, "#17324d"),
        frame("screen", "Product details", 390, "#fafbf6"),
        part(
            "back",
            "rectangle",
            "screen",
            [12., 8., 44., 28.],
            "#17324d22",
        ),
        part(
            "banner",
            "rectangle",
            "screen",
            [0., 60., 390., 90.],
            "#e9a15f",
        ),
        node(
            "card",
            "group",
            Some("screen"),
            json!({"name":"Card","x":24,"y":420,"width":342,"height":240,"radius":18,
                "fill":"#e8edf4","layout":{"mode":"column","padding":24,"gap":16}}),
        ),
        text("price", "card", "48.50 per month", 20, "#17324d"),
        part("tabs", "group", "screen", [16., 764., 358., 64.], "#17324d"),
        // Over the end of the banner.
        part(
            "offer",
            "rectangle",
            "screen",
            [292., 122., 74., 44.],
            "#1f6f5c",
        ),
        node(
            "chips",
            "group",
            Some("screen"),
            json!({"name":"Chips","x":24,"y":190,"width":342,"height":"hug","radius":18,"fill":"#eef3ea",
                "layout":{"mode":"row","padding":[12,16],"gap":8,"wrap":true}}),
        ),
        frame("night", "Night", 390, "#10243a"),
        part(
            "moon",
            "rectangle",
            "night",
            [147.5, 300., 96., 96.],
            "#fff1c4",
        ),
        // Out of the frame on two sides.
        part(
            "sticker",
            "rectangle",
            "night",
            [-36., -28., 120., 72.],
            "#c2562f",
        ),
        node(
            "ticket",
            "group",
            Some("night"),
            json!({"name":"Ticket","x":65,"y":560,"width":260,"height":96,"radius":12,"rotate":-14,
                "fill":"#fff1c4","layout":{"mode":"row","padding":[16,20],"gap":24}}),
        ),
        part("stub", "rectangle", "ticket", [0., 0., 48., 64.], "#c2562f"),
        part(
            "seat",
            "rectangle",
            "ticket",
            [0., 0., 124., 64.],
            "#17324d",
        ),
    ];
    for (index, width) in [72., 104., 56., 88., 120., 64., 96.]
        .into_iter()
        .enumerate()
    {
        let id = format!("chip-{index}");
        operations.push(part(
            &id,
            "rectangle",
            "chips",
            [0., 0., width, 32.],
            "#c9d8c4",
        ));
    }
    for index in 0..2 {
        let id = format!("row-{index}");
        let props = json!({"name":"Row","componentId":"row"});
        operations.push(node(&id, "instance", Some("card"), props));
    }
    // Enough for a second row.
    let more = [
        "Cart",
        "Address and delivery",
        "Payment",
        "Receipt",
        "Returns",
        "Search",
    ];
    for index in 0..12 {
        let name = more[index % more.len()];
        operations.push(frame(&format!("more-{index}"), name, 390, "#dbe8d3"));
    }
    // Smaller than what is written about them.
    operations.extend([
        part(
            "icon",
            "rectangle",
            "more-0",
            [48., 300., 24., 24.],
            "#1f6f5c",
        ),
        part(
            "mark",
            "rectangle",
            "more-0",
            [30., 12., 10., 10.],
            "#1f6f5c",
        ),
    ]);
    apply(&project, operations);
}

fn apply(project: &fagent_storage::ProjectHandle, operations: Vec<Value>) {
    let request: BatchRequest = serde_json::from_value(json!({
        "projectId":project.id(),"idempotencyKey":"seed","operations":operations
    }))
    .unwrap();
    project.apply_batch(request).unwrap();
}
