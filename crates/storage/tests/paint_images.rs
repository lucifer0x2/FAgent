//! An asset that only a paint refers to: guarded with its page, carried by a bundle and readable
//! after it, and refused while it does not exist.
mod common;
use common::*;
use fagent_storage::*;
use serde_json::json;

#[test]
fn the_image_of_a_paint_is_guarded_and_travels_with_the_project() {
    let (_temp, store, p) = setup();
    let ids: Vec<String> = (0..2)
        .map(|i| {
            let request = asset_request(&p, i, &format!("image{i}"));
            p.import_asset(request).unwrap().asset.id
        })
        .collect();
    let paint = |id: &str| json!({"type":"image","assetId":id,"fit":"tile","scale":0.5});
    let mut ops = initial();
    let style = |value| Operation::UpsertStyle {
        style: Style {
            id: "photo".into(),
            name: "Photo".into(),
            kind: "fill".into(),
            value,
        },
    };
    ops.push(style(paint(&ids[0])));
    ops.push(create(
        "styled",
        NodeKind::Rectangle,
        Some("frame"),
        json!({"width":40,"height":40,"fill":{"styleId":"photo"}}),
    ));
    ops.push(create(
        "hovered",
        NodeKind::Rectangle,
        Some("frame"),
        json!({"width":40,"height":40,"states":{"hover":{"fill":paint(&ids[1])}}}),
    ));
    p.apply_batch(request(&p, 2, "paint", ops)).unwrap();

    let context = edit_context(p.snapshot().unwrap(), vec!["page".into()]).unwrap();
    let keys = context["dependencies"].as_array().unwrap();
    for id in &ids {
        assert!(keys.contains(&json!(format!("asset:{id}"))), "{context}");
    }

    let bundle = p.export_bundle().unwrap();
    let imported = store.import_bundle("copy", &bundle.bytes).unwrap();
    let after = imported.snapshot().unwrap();
    assert_eq!(after.nodes, p.snapshot().unwrap().nodes);
    assert_eq!(after.styles, p.snapshot().unwrap().styles);
    for id in &ids {
        assert_eq!(imported.read_asset(id).unwrap().1, png());
    }

    let gone = p.apply_batch(request(&p, 3, "gone", vec![style(paint("gone"))]));
    let error = gone.unwrap_err();
    assert_eq!(error.field.as_deref(), Some("fill.assetId"), "{error:?}");
    assert_eq!(p.snapshot().unwrap().revision, 3);
}
