//! Storage rules of per-node `responsive` entries (Task 58): shape, kinds, the size checks
//! at every viewport width interval, and instances.
mod common;
use common::{asset_request, create, request, setup};
use fagent_storage::*;
use serde_json::{json, Value};

fn update(id: &str, props: Value) -> Operation {
    Operation::UpdateNode {
        merge: true,
        id: id.into(),
        props,
    }
}

fn token(id: &str, value: Value) -> Operation {
    Operation::UpsertToken {
        token: Token {
            id: id.into(),
            name: id.into(),
            token_type: "dimension".into(),
            value,
        },
    }
}

fn entry(max_width: u32, props: Value) -> Value {
    json!({"maxWidth":max_width,"props":props})
}

/// A rejected batch rolls back: the snapshot is unchanged.
fn reject(p: &Project, bad: Operation) -> StorageError {
    let before = p.snapshot().unwrap();
    let error = p
        .apply_batch(request(
            p,
            before.revision,
            "retryable",
            vec![update("frame", json!({"name":"must roll back"})), bad],
        ))
        .unwrap_err();
    assert_eq!(error.code, "VALIDATION_FAILED", "{error:?}");
    assert_eq!(p.snapshot().unwrap(), before);
    error
}

fn accept(p: &Project, ops: Vec<Operation>) {
    let revision = p.snapshot().unwrap().revision;
    let key = format!("accept-{revision}");
    p.apply_batch(request(p, revision, &key, ops)).unwrap();
}

fn fixture() -> Vec<Operation> {
    vec![
        token("narrow", json!({"default":120,"themes":{}})),
        create("page", NodeKind::Page, None, json!({})),
        create(
            "frame",
            NodeKind::Frame,
            Some("page"),
            json!({"width":1200,"height":800,"layout":{"mode":"free"}}),
        ),
        create(
            "panel",
            NodeKind::Frame,
            Some("frame"),
            json!({"width":600,"height":400,"layout":{"mode":"column"}}),
        ),
        create(
            "box",
            NodeKind::Rectangle,
            Some("panel"),
            json!({"width":"50%","height":20}),
        ),
        create("group", NodeKind::Group, Some("frame"), json!({})),
        create(
            "label",
            NodeKind::Text,
            Some("frame"),
            json!({"text":"Hi","fontId":"font_bundled","fontSize":16,"lineHeight":24}),
        ),
    ]
}

fn project() -> (tempfile::TempDir, Store, std::sync::Arc<Project>) {
    let (temp, store, p) = setup();
    p.apply_batch(request(&p, 0, "fixture", fixture())).unwrap();
    (temp, store, p)
}

#[test]
fn every_layer_kind_accepts_a_list_with_token_refs() {
    let (_temp, _store, p) = project();
    let asset = p.import_asset(asset_request(&p, 1, "png")).unwrap();
    let list = json!([
        entry(
            400,
            json!({"width":{"tokenId":"narrow"},"x":0,"y":-4,"visible":false})
        ),
        entry(
            800,
            json!({"height":"hug","minWidth":10,"maxWidth":900,"minHeight":0,"maxHeight":99})
        ),
    ]);
    accept(
        &p,
        vec![
            create(
                "pic",
                NodeKind::Image,
                Some("frame"),
                json!({"width":10,"height":10,"assetId":asset.asset.id,"responsive":list}),
            ),
            update("panel", json!({"responsive":list})),
            update(
                "box",
                json!({"responsive":[entry(600, json!({"width":"100%"}))]}),
            ),
            update("group", json!({"responsive":list})),
            update("label", json!({"responsive":list})),
        ],
    );
    let nodes = resolved_nodes(&p.snapshot().unwrap()).unwrap();
    let label = nodes.iter().find(|n| n.id == "label").unwrap();
    assert_eq!(label.props["responsive"][0]["props"]["width"], 120);
    // `[]` means none.
    accept(&p, vec![update("label", json!({"responsive":[]}))]);
}

#[test]
fn malformed_lists_and_placements_are_rejected_with_their_field() {
    let (_temp, _store, p) = project();
    let one = entry(600, json!({"width":10}));
    let cases = [
        (Value::Array(vec![one.clone(); 9]), "props.responsive"),
        (
            json!([one.clone(), one.clone()]),
            "props.responsive[1].maxWidth",
        ),
        (json!([entry(0, json!({}))]), "props.responsive[0].maxWidth"),
        (
            json!([entry(100_001, json!({}))]),
            "props.responsive[0].maxWidth",
        ),
        (json!([{"maxWidth":600}]), "props.responsive[0]"),
        (
            json!([{"maxWidth":600,"props":{},"layout":{}}]),
            "props.responsive[0]",
        ),
        (
            json!([entry(600, json!({"fill":"#fff"}))]),
            "props.responsive[0].props.fill",
        ),
        (
            json!([entry(600, json!({"layout":{"mode":"row"}}))]),
            "props.responsive[0].props.layout",
        ),
        (
            json!([entry(600, json!({"responsive":[]}))]),
            "props.responsive[0].props.responsive",
        ),
        (
            json!([entry(600, json!({"visible":"no"}))]),
            "props.responsive[0].props.visible",
        ),
        (
            json!([entry(600, json!({"x":100_001}))]),
            "props.responsive[0].props.x",
        ),
        (
            json!([entry(600, json!({"width":"120%"}))]),
            "props.responsive[0].props.width",
        ),
    ];
    for (list, field) in cases {
        let error = reject(&p, update("group", json!({"responsive":list})));
        assert_eq!(error.field.as_deref(), Some(field), "{error:?}");
    }
    let error = reject(&p, update("page", json!({"responsive":[]})));
    assert_eq!(error.field.as_deref(), Some("props.responsive"));
    let error = reject(&p, update("frame", json!({"responsive":[one]})));
    assert_eq!(error.field.as_deref(), Some("props.responsive"));
    assert!(error.message.contains("root frame"), "{error:?}");
}

/// The size checks run at every width interval of the node's and its ancestors' lists.
#[test]
fn size_rules_hold_at_every_width_interval() {
    let (_temp, _store, p) = project();
    let hug_at_600 = json!({"responsive":[entry(600, json!({"width":"hug"}))]});
    let error = reject(&p, update("panel", hug_at_600.clone()));
    assert_eq!(error.field.as_deref(), Some("width"));
    assert!(
        error.message.ends_with("at viewport widths up to 600"),
        "{error:?}"
    );
    accept(
        &p,
        vec![
            update(
                "box",
                json!({"responsive":[entry(600, json!({"width":200}))]}),
            ),
            update("panel", hug_at_600),
        ],
    );
    // A fill child of a parent that hugs only at <= 600.
    let error = reject(&p, update("box", json!({"width":"fill","responsive":null})));
    assert!(
        error.message.starts_with("Fill inside a hug axis"),
        "{error:?}"
    );
    accept(
        &p,
        vec![update(
            "box",
            json!({"width":"fill","responsive":[entry(600, json!({"width":200}))]}),
        )],
    );
    // min > max only in an entry.
    let error = reject(
        &p,
        update(
            "label",
            json!({"minWidth":10,"responsive":[entry(500, json!({"maxWidth":5}))]}),
        ),
    );
    assert_eq!(error.field.as_deref(), Some("bounds"));
    assert!(error.message.ends_with("up to 500"), "{error:?}");
}

#[test]
fn a_wrapping_row_fill_child_needs_min_width_in_every_entry() {
    let (_temp, _store, p) = project();
    accept(
        &p,
        vec![
            update("panel", json!({"layout":{"mode":"row","wrap":true}})),
            create(
                "card",
                NodeKind::Rectangle,
                Some("panel"),
                json!({"width":"fill","minWidth":120,"height":40}),
            ),
        ],
    );
    let error = reject(
        &p,
        update(
            "card",
            json!({"responsive":[entry(600, json!({"minWidth":0}))]}),
        ),
    );
    assert_eq!(error.field.as_deref(), Some("minWidth"));
    assert!(error.message.ends_with("up to 600"), "{error:?}");
}

fn components() -> Vec<Operation> {
    vec![
        create(
            "master",
            NodeKind::Frame,
            Some("page"),
            json!({"component":{"name":"Card"},"width":300,"height":100,
                "responsive":[entry(600, json!({"width":200}))]}),
        ),
        create(
            "icon",
            NodeKind::Rectangle,
            Some("master"),
            json!({"width":40,"height":40,"responsive":[entry(600, json!({"visible":false}))]}),
        ),
        create(
            "placed",
            NodeKind::Instance,
            Some("frame"),
            json!({"componentId":"master"}),
        ),
    ]
}

fn expanded(p: &Project, id: &str) -> Value {
    let nodes = resolved_expanded_nodes(&p.snapshot().unwrap(), "default").unwrap();
    nodes.into_iter().find(|n| n.id == id).unwrap().props
}

#[test]
fn instances_patch_the_root_list_and_overrides_replace_a_descendant_list() {
    let (_temp, _store, p) = project();
    accept(&p, components());
    assert_eq!(
        expanded(&p, "placed")["responsive"][0]["props"]["width"],
        200
    );
    assert_eq!(
        expanded(&p, "placed/icon")["responsive"][0]["props"]["visible"],
        false
    );
    let own = json!([entry(500, json!({"width":150,"x":4}))]);
    let swapped = json!([entry(900, json!({"width":20}))]);
    accept(
        &p,
        vec![update(
            "placed",
            json!({"responsive":own,"overrides":{"icon":{"responsive":swapped}}}),
        )],
    );
    assert_eq!(expanded(&p, "placed")["responsive"], own);
    assert_eq!(expanded(&p, "placed/icon")["responsive"], swapped);
    for key in ["x", "y"] {
        let list = json!([entry(500, json!({key:1}))]);
        let error = reject(
            &p,
            update("placed", json!({"overrides":{"icon":{"responsive":list}}})),
        );
        let field = format!("props.overrides.icon.responsive[0].props.{key}");
        assert_eq!(error.field.as_deref(), Some(field.as_str()), "{error:?}");
    }
}

/// A scene root ignores its own list at render, so validation never patches it.
#[test]
fn scene_roots_keep_their_base_and_placed_instances_apply_the_root_list() {
    let (_temp, _store, p) = project();
    // Rendered alone the master hugs: a child filling its height only in an entry fails.
    accept(
        &p,
        vec![
            create(
                "hugging",
                NodeKind::Frame,
                Some("page"),
                json!({"component":{"name":"Hug"},"width":300,"height":"hug",
                    "layout":{"mode":"column"},"responsive":[entry(600, json!({"height":400}))]}),
            ),
            create(
                "inner",
                NodeKind::Rectangle,
                Some("hugging"),
                json!({"width":10,"height":100}),
            ),
        ],
    );
    let fill = json!({"responsive":[entry(600, json!({"height":"fill"}))]});
    let error = reject(&p, update("inner", fill));
    assert_eq!(error.field.as_deref(), Some("height"), "{error:?}");
    assert!(
        error.message.starts_with("Fill inside a hug axis"),
        "{error:?}"
    );
    assert!(error.message.ends_with("up to 600"), "{error:?}");
    // The master's own hug entry is ignored alone, so its 50% child is valid ...
    accept(
        &p,
        vec![
            create(
                "card",
                NodeKind::Frame,
                Some("page"),
                json!({"component":{"name":"Card"},"width":300,"height":100,
                    "layout":{"mode":"column"},"responsive":[entry(600, json!({"width":"hug"}))]}),
            ),
            create(
                "half",
                NodeKind::Rectangle,
                Some("card"),
                json!({"width":"50%","height":10}),
            ),
            create(
                "root-copy",
                NodeKind::Instance,
                Some("page"),
                json!({"componentId":"card","responsive":[]}),
            ),
        ],
    );
    // ... but an instance inside a frame applies it, and the child fails at 600.
    let error = reject(
        &p,
        create(
            "placed",
            NodeKind::Instance,
            Some("frame"),
            json!({"componentId":"card"}),
        ),
    );
    assert_eq!(error.field.as_deref(), Some("width"), "{error:?}");
    assert!(error.message.ends_with("up to 600"), "{error:?}");
}

#[test]
fn root_lists_are_allowed_where_render_ignores_them() {
    let (_temp, _store, p) = project();
    let list = json!([entry(600, json!({"width":50}))]);
    accept(
        &p,
        vec![
            update("frame", json!({"responsive":[]})),
            create(
                "master",
                NodeKind::Frame,
                Some("page"),
                json!({"component":{"name":"Tile"},"width":100,"height":100,"responsive":list}),
            ),
            // A page-level instance inherits the master root's list and is a scene root.
            create(
                "loose",
                NodeKind::Instance,
                Some("page"),
                json!({"componentId":"master","x":300}),
            ),
        ],
    );
    accept(
        &p,
        vec![update(
            "loose",
            json!({"responsive":[entry(500, json!({"width":40}))]}),
        )],
    );
}

#[test]
fn positions_are_rejected_in_component_root_and_root_instance_entries() {
    let (_temp, _store, p) = project();
    accept(&p, components());
    let error = reject(
        &p,
        update("master", json!({"responsive":[entry(600, json!({"x":4}))]})),
    );
    assert_eq!(error.field.as_deref(), Some("props.responsive[0].props.x"));
    assert!(error.message.contains("component root"), "{error:?}");
    accept(
        &p,
        vec![create(
            "loose",
            NodeKind::Instance,
            Some("page"),
            json!({"componentId":"master"}),
        )],
    );
    let list = json!([entry(500, json!({"width":40})), entry(900, json!({"y":2}))]);
    let error = reject(&p, update("loose", json!({"responsive":list})));
    assert_eq!(error.field.as_deref(), Some("props.responsive[1].props.y"));
    // A nested master's entries apply at render, so it keeps position entries.
    accept(
        &p,
        vec![create(
            "nested",
            NodeKind::Frame,
            Some("frame"),
            json!({"component":{"name":"Nested"},"width":50,"height":50,
                "responsive":[entry(600, json!({"x":4}))]}),
        )],
    );
    // Inside a frame an instance keeps its own position entries.
    accept(
        &p,
        vec![update(
            "placed",
            json!({"responsive":[entry(500, json!({"x":4}))]}),
        )],
    );
}

#[test]
fn a_disallowed_key_with_a_token_names_the_shape_rule() {
    let (_temp, _store, p) = project();
    let list = json!([entry(600, json!({"opacity":{"tokenId":"missing"}}))]);
    let error = reject(&p, update("group", json!({"responsive":list})));
    assert_eq!(
        error.field.as_deref(),
        Some("props.responsive[0].props.opacity")
    );
    assert!(
        error.message.starts_with("Entries may set only"),
        "{error:?}"
    );
}
