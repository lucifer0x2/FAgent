//! Synthetic projects for the examples.
use fagent_storage::{BatchRequest, ImportAssetRequest, Storage};
use serde_json::{json, Value};

/// Two projects: `storefront` with a component, `screens` screens and an image, and an empty one.
/// Returns the ID of the first.
pub fn seed(storage: &Storage, screens: usize) -> String {
    let project = storage.create_project("storefront", "Storefront").unwrap();
    storage.create_project("brand-kit", "Thương hiệu").unwrap();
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
    let mut operations = vec![
        node("components", "page", None, json!({"name":"Components"})),
        node("home", "page", None, json!({"name":"Home"})),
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
    ];
    for screen in 0..screens {
        let id = format!("screen-{screen}");
        let (width, name) = match screen % 3 {
            0 => (390, format!("Phone {}", screen / 3 + 1)),
            _ => (960, format!("Desktop {}", screen - screen / 3)),
        };
        operations.push(node(
            &id,
            "frame",
            Some("home"),
            json!({"name":name,"width":width,"height":720,"fill":"#f5f7fa",
                "layout":{"mode":"column","padding":32,"gap":20}}),
        ));
        let heading = format!("Xin chào, storefront {}", screen + 1);
        operations.push(text(&format!("{id}-title"), &id, &heading, 28, "#1267d6"));
        for card in 0..3 {
            operations.push(node(
                &format!("{id}-card-{card}"),
                "instance",
                Some(&id),
                json!({"componentId":"card",
                    "overrides":{"card-title":{"text":format!("Product {}", card + 1)}}}),
            ));
        }
    }
    let import = ImportAssetRequest {
        project_id: project.id().into(),
        expected_revision: 0,
        idempotency_key: "image".into(),
        media_type: "image/png".into(),
        bytes: image,
        font: None,
    };
    let asset = project.import_asset(import).unwrap().asset.id;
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
