//! Synthetic projects for the examples.
use fagent_storage::{BatchRequest, ImportAssetRequest, ProjectHandle, Storage};
use serde_json::{json, Value};

#[allow(dead_code)] // Only one of the examples draws it.
mod effects;
#[allow(unused_imports)]
pub use effects::effects;

#[allow(dead_code)] // Only one of the examples draws it.
mod icons;
#[allow(unused_imports)]
pub use icons::icons;

#[allow(dead_code)] // Only one of the examples draws it.
mod measures;
#[allow(unused_imports)]
pub use measures::measures;

/// Six projects. `storefront` has a phone app of three detailed screens on its first page, a
/// page of `screens` instance screens with an image, and a components page; three are two plain
/// screens and two have an empty page. Returns the ID of `storefront`.
pub fn seed(storage: &Storage, screens: usize) -> String {
    let project = storage.create_project("storefront", "Storefront").unwrap();
    for (slug, name, fill) in [
        ("brand-kit", "Café kit", "#f3d9b1"),
        ("field-notes", "Field notes", "#dbe8d3"),
        ("night-train", "Night train", "#2b2745"),
    ] {
        small(storage, slug, name, fill);
    }
    empty(storage, "harbor", "Harbor");
    empty(storage, "tide-clock", "Tide clock");
    let mut operations = phone_app();
    operations.extend([
        node("components", "page", None, json!({"name":"Components"})),
        node("home", "page", None, json!({"name":"Website"})),
        node(
            "card",
            "frame",
            Some("components"),
            json!({"name":"Card","component":{"name":"Card"},"width":300,"height":"hug",
                "fill":"#ffffff","radius":12,
                "shadow":[{"x":0,"y":4,"blur":16,"color":"#1d243322"}],
                "layout":{"mode":"column","padding":16,"gap":8}}),
        ),
        text("card-title", "card", "Card title", 18, "#1d2433"),
        text(
            "card-body",
            "card",
            "A short description of the card.",
            14,
            "#616975",
        ),
    ]);
    for screen in 0..screens {
        let id = format!("screen-{screen}");
        let (width, height, name) = match screen % 3 {
            0 => (390, 720, format!("Phone {}", screen / 3 + 1)),
            // Every other one is a long page.
            1 => (960, 1500, format!("Desktop {}", screen - screen / 3)),
            _ => (960, 720, format!("Desktop {}", screen - screen / 3)),
        };
        operations.push(node(
            &id,
            "frame",
            Some("home"),
            json!({"name":name,"width":width,"height":height,"fill":"#f5f7fa",
                "layout":{"mode":"column","padding":32,"gap":20}}),
        ));
        let heading = format!("Crème brûlée, screen {}", screen + 1);
        operations.push(text(&format!("{id}-title"), &id, &heading, 28, "#1267d6"));
        for card in 0..3 {
            let mut overrides = json!({"card-title":{"text":format!("Product {}", card + 1)}});
            if card == 1 {
                overrides["card-body"] =
                    json!({"text":"The last one in stock, so be quick.","fill":"#b4541f"});
            }
            operations.push(node(
                &format!("{id}-card-{card}"),
                "instance",
                Some(&id),
                json!({"componentId":"card","overrides":overrides}),
            ));
        }
    }
    let asset = picture(&project);
    operations.push(node(
        "screen-1-image",
        "image",
        Some("screen-1"),
        json!({"assetId":asset,"width":160,"height":96,"radius":8}),
    ));
    for (index, operations) in operations.chunks(500).enumerate() {
        let request: BatchRequest = serde_json::from_value(json!({
            "projectId":project.id(),"idempotencyKey":format!("seed-{index}"),"operations":operations
        }))
        .unwrap();
        project.apply_batch(request).unwrap();
    }
    project.id().to_owned()
}

fn node(id: &str, kind: &str, parent: Option<&str>, props: Value) -> Value {
    json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props})
}

fn text(id: &str, parent: &str, text: &str, size: u32, fill: &str) -> Value {
    node(
        id,
        "text",
        Some(parent),
        json!({"text":text,"width":260,"height":"hug","fontId":"font_bundled","fontSize":size,
            "lineHeight":size * 7 / 5,"fill":fill}),
    )
}

/// One page with two plain screens.
fn small(storage: &Storage, slug: &str, name: &str, fill: &str) {
    let project = storage.create_project(slug, name).unwrap();
    let mut operations = vec![node("main", "page", None, json!({"name":"Main"}))];
    for screen in ["one", "two"] {
        operations.push(node(
            screen,
            "frame",
            Some("main"),
            json!({"name":format!("Screen {screen}"),"width":390,"height":844,"fill":fill,
                "radius":32,"clip":true,"layout":{"mode":"column","padding":32,"gap":16}}),
        ));
        let title = format!("{screen}-title");
        operations.push(text(&title, screen, name, 40, "#c2562f"));
    }
    let request: BatchRequest = serde_json::from_value(json!({
        "projectId":project.id(),"idempotencyKey":"seed","operations":operations
    }))
    .unwrap();
    project.apply_batch(request).unwrap();
}

/// A project with a page and nothing on it.
pub fn empty(storage: &Storage, slug: &str, name: &str) {
    let project = storage.create_project(slug, name).unwrap();
    let request: BatchRequest = serde_json::from_value(json!({
        "projectId":project.id(),"idempotencyKey":"seed",
        "operations":[node("main", "page", None, json!({"name":"Main"}))]
    }))
    .unwrap();
    project.apply_batch(request).unwrap();
}

/// Imports a small image and returns its ID.
fn picture(project: &ProjectHandle) -> String {
    let (width, height) = (64u32, 64u32);
    let mut image = Vec::new();
    let mut encoder = png::Encoder::new(&mut image, width, height);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    let pixels: Vec<u8> = (0..width * height)
        .flat_map(|i| {
            let (x, y) = (i % width, i / width);
            [(x * 4) as u8, (y * 4) as u8, 180]
        })
        .collect();
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    let import = ImportAssetRequest {
        project_id: project.id().into(),
        expected_revision: 0,
        idempotency_key: "image".into(),
        media_type: "image/png".into(),
        bytes: image,
        font: None,
    };
    project.import_asset(import).unwrap().asset.id
}

/// A project whose names are longer than the inspector's rows, with a node of every kind.
#[allow(dead_code)] // Only one of the examples draws it.
pub fn tokens(storage: &Storage) {
    let project = storage.create_project("tokens", "Token names").unwrap();
    let asset = picture(&project);
    let token = |id: &str, name: &str, kind: &str, value: Value| json!({"op":"upsert_token","token":{"id":id,"name":name,"type":kind,"value":value}});
    let color = |id: &str| json!({"tokenId":id});
    let operations = [
        token("paper", "Surface/raised card", "color", json!("#fffaf0")),
        token(
            "edge",
            "Border/hairline on raised surfaces",
            "color",
            json!("#17324d66"),
        ),
        token("round", "Radius/extra large card", "dimension", json!(28)),
        token("space", "Space/4", "dimension", json!(16)),
        json!({"op":"upsert_style","style":{"id":"dusk","name":"Gradient/dusk over the harbor",
            "kind":"fill","value":{"type":"linear","angle":90,
                "stops":[[0,"#e9a15f"],[1,color("edge")]]}}}),
        node("page", "page", None, json!({"name":"Cards"})),
        node(
            "master",
            "frame",
            Some("page"),
            json!({"name":"Badge","component":{"name":"Badge"},
            "width":120,"height":32,"radius":16,"fill":"#1f6f5c"}),
        ),
        node(
            "card",
            "frame",
            Some("page"),
            json!({"name":"Card","width":342,"height":"hug",
            "radius":color("round"),"clip":true,"fill":color("paper"),
            "stroke":{"color":color("edge"),"width":2,"align":"inside"},
            "shadow":[{"y":8,"blur":20,"color":"#17324d33"}],
            "layout":{"mode":"column","padding":[24, color("space")],"gap":color("space")},
            "animations":[{"name":"fade-in","duration":300,"easing":"ease-out",
                "keyframes":[{"opacity":0,"fill":"#ffffff"},{"opacity":1}]}]}),
        ),
        node(
            "swatch",
            "rectangle",
            Some("card"),
            json!({"name":"Swatch","width":294,"height":90,
            "radius":12,"fill":{"styleId":"dusk"}}),
        ),
        text("title", "card", "Every kind of layer", 20, "#17324d"),
        node(
            "badge",
            "instance",
            Some("card"),
            json!({"name":"Badge","componentId":"master"}),
        ),
        node(
            "photo",
            "image",
            Some("card"),
            json!({"name":"Photo","assetId":asset,"width":64,"height":64,"radius":8}),
        ),
        node(
            "group",
            "group",
            Some("card"),
            json!({"name":"Group","width":294,"height":20}),
        ),
        node(
            "sign",
            "vector",
            Some("card"),
            json!({"name":"Icon","width":32,"path":"M4 12h16M12 4v16",
                "stroke":{"color":color("edge"),"width":2}}),
        ),
    ];
    let request: BatchRequest = serde_json::from_value(json!({
        "projectId":project.id(),"idempotencyKey":"seed","operations":operations
    }))
    .unwrap();
    project.apply_batch(request).unwrap();
}

/// The first page of `storefront`: three phone screens with nested groups, a fade-in and a
/// chart, so the layers card and the inspector have something to show.
fn phone_app() -> Vec<Value> {
    let mut operations = vec![node("app", "page", None, json!({"name":"Mobile app"}))];
    for (id, name, fill) in [
        ("welcome", "Welcome", "#17324d"),
        ("details", "Product details", "#fafbf6"),
        ("checkout", "Checkout", "#eef3ea"),
    ] {
        let ink = if id == "welcome" {
            "#ffffff"
        } else {
            "#17324d"
        };
        operations.push(node(
            id,
            "frame",
            Some("app"),
            json!({"name":name,"width":390,"height":844,"radius":32,"clip":true,"fill":fill,
                "layout":{"mode":"free"},"animations":[{"name":"fade-in","duration":300,
                    "easing":"ease-out","keyframes":[{"opacity":0},{"opacity":1}]}]}),
        ));
        let part = |suffix: &str| format!("{id}-{suffix}");
        operations.push(node(
            &part("status"),
            "group",
            Some(id),
            json!({"name":"Status bar","x":0,"y":0,"width":390,"height":44,"layout":{"mode":"free"}}),
        ));
        operations.push(label(
            &part("time"),
            &part("status"),
            "9:41",
            [32, 14, 60],
            14,
            ink,
        ));
        operations.push(node(
            &part("hero"),
            "rectangle",
            Some(id),
            json!({"name":"Hero","x":0,"y":44,"width":390,"height":270,"fill":"#e9a15f"}),
        ));
        operations.push(node(
            &part("sun"),
            "rectangle",
            Some(id),
            json!({"name":"Sun","x":230,"y":90,"width":96,"height":96,"radius":48,"fill":"#fff1c4"}),
        ));
        operations.push(label(&part("title"), id, name, [32, 340, 326], 32, ink));
        operations.push(node(
            &part("metrics"),
            "group",
            Some(id),
            json!({"name":"Order metrics","x":24,"y":420,"width":342,"height":96,"radius":18,
                "fill":"#7f9bb333","layout":{"mode":"row","padding":16,"gap":8}}),
        ));
        for (index, (name, value)) in [("Price", "48"), ("Rating", "4.9"), ("Stock", "12")]
            .into_iter()
            .enumerate()
        {
            let metric = part(&format!("metric-{index}"));
            operations.push(node(
                &metric,
                "group",
                Some(&part("metrics")),
                json!({"name":name,"width":98,"height":64,"layout":{"mode":"free"}}),
            ));
            let value_id = format!("{metric}-value");
            operations.push(label(&value_id, &metric, value, [0, 0, 98], 22, ink));
            let name_id = format!("{metric}-name");
            operations.push(label(&name_id, &metric, name, [0, 34, 98], 13, ink));
        }
        operations.push(node(
            &part("buy"),
            "group",
            Some(id),
            json!({"name":"Main button","x":32,"y":740,"width":326,"height":60,"radius":30,
                "fill":{"type":"linear","angle":90,"stops":[[0,"#1f6f5c"],[1,"#17324d"]]},
                "stroke":{"color":"#ffffff66","width":2,"align":"inside"},
                "shadow":[{"y":8,"blur":20,"color":"#17324d33"}],"layout":{"mode":"free"}}),
        ));
        operations.push(label(
            &part("buy-label"),
            &part("buy"),
            "Continue",
            [120, 18, 120],
            17,
            "#ffffff",
        ));
    }
    operations
}

/// A text at `[x, y, width]` in its parent.
fn label(id: &str, parent: &str, text: &str, at: [u32; 3], size: u32, fill: &str) -> Value {
    let [x, y, width] = at;
    node(
        id,
        "text",
        Some(parent),
        json!({"text":text,"x":x,"y":y,"width":width,"height":size * 7 / 5,
            "fontId":"font_bundled","fontSize":size,"lineHeight":size * 7 / 5,"fill":fill}),
    )
}
