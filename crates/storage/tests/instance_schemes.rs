mod common;
mod schemes;
use common::*;
use fagent_storage::*;
use serde_json::{json, Value};

fn props<'a>(nodes: &'a [Node], id: &str) -> &'a Value {
    &nodes.iter().find(|n| n.id == id).unwrap().props
}

#[test]
fn placed_scopes_merge_paint_states_styles_and_keep_authored_source() {
    let (_temp, _store, p) = setup();
    p.apply_batch(request(&p, 0, "fixture", schemes::fixture()))
        .unwrap();
    let authored = p.snapshot().unwrap();
    for global in ["default", "night", "day"] {
        let nodes = resolved_expanded_nodes(&authored, global).unwrap();
        let root = props(&nodes, "one");
        assert_eq!(root["effectiveTheme"], "night");
        assert_eq!(root["fill"], "#abcdef");
        assert_eq!(
            root["stroke"],
            json!({"color":"#123456","width":2,"align":"outside"})
        );
        assert_eq!(root["radius"], 8);
        assert_eq!(root["opacity"], 0.9);
        assert_eq!(root["shadow"][0]["color"], "#eeeeee");
        let box_props = props(&nodes, "one/box");
        assert_eq!(
            box_props["stroke"],
            json!({"color":"#f00","width":2,"align":"center"})
        );
        assert_eq!(box_props["shadow"], json!([{"blur":6,"color":"#eeeeee"}]));
        assert_eq!(
            box_props["states"]["hover"],
            json!({"fill":"#00f","opacity":0.4,"stroke":{"color":"#0f0","width":3}})
        );
        assert_eq!(box_props["states"]["focus"]["stroke"]["color"], "#eeeeee");
        assert_eq!(box_props["states"]["pressed"]["opacity"], 0.2);
        assert_eq!(box_props["radius"], json!([1, 2]));
        assert_eq!(box_props["opacity"], 0.7);
        assert_eq!(props(&nodes, "one/nested")["fill"], "#eeeeee");
        assert_eq!(props(&nodes, "one/inner")["fill"], "#111111");
        assert_eq!(props(&nodes, "one/label")["fill"], "#eeeeee");
        assert_eq!(props(&nodes, "one/label")["fontId"], "font_bundled");
        assert_eq!(props(&nodes, "two/box")["fill"], "#008800");
        assert_eq!(props(&nodes, "box")["fill"], "#008800");
    }
    assert_eq!(p.snapshot().unwrap().nodes, authored.nodes);
    assert_eq!(
        props(&authored.nodes, "box")["stroke"]["color"],
        json!({"tokenId":"ink"})
    );
    let all: Vec<_> = instances::expand(&authored.nodes).unwrap();
    assert_eq!(
        referenced_font_ids(&authored, &all.iter().collect::<Vec<_>>()).unwrap(),
        std::collections::BTreeSet::from(["font_bundled".into()])
    );
}

#[test]
fn explicit_instance_theme_wins_master_root_and_nearest_nested_scope() {
    let (_temp, _store, p) = setup();
    let mut ops = schemes::fixture();
    ops.push(Operation::UpdateNode {
        merge: false,
        id: "master".into(),
        props: json!({"theme":"default"}),
    });
    p.apply_batch(request(&p, 0, "fixture", ops)).unwrap();
    let nodes = resolved_expanded_nodes(&p.snapshot().unwrap(), "night").unwrap();
    assert_eq!(props(&nodes, "one/box")["effectiveTheme"], "default");
    assert_eq!(props(&nodes, "two/box")["effectiveTheme"], "day");
    assert_eq!(props(&nodes, "two/inner")["effectiveTheme"], "default");
}

#[test]
fn invalid_themes_and_full_merged_paint_fail_atomically_with_override_paths() {
    let (_temp, _store, p) = setup();
    p.apply_batch(request(&p, 0, "fixture", schemes::fixture()))
        .unwrap();
    let before = p.snapshot().unwrap();
    for (i, (patch, code, field)) in [
        (json!({"theme":"unknown"}), "UNKNOWN_THEME", "props.theme"),
        (json!({"theme":42}), "VALIDATION_FAILED", "props.theme"),
        (
            json!({"overrides":{"box":{"stroke":{"color":"red"}}}}),
            "VALIDATION_FAILED",
            "props.overrides.box.stroke.color",
        ),
        (
            json!({"overrides":{"label":{"states":{"hover":{"shadow":[{"color":"#000","inset":true}]}}}}}),
            "VALIDATION_FAILED",
            "props.overrides.label.states.hover.shadow[0].inset",
        ),
        (
            json!({"overrides":{"label":{"stroke":{"color":"#fff","dash":[1,2]}}}}),
            "VALIDATION_FAILED",
            "props.overrides.label.stroke.dash",
        ),
        (
            json!({"overrides":{"box":{"radius":-1}}}),
            "VALIDATION_FAILED",
            "props.overrides.box.radius",
        ),
        (
            json!({"overrides":{"box":{"opacity":2}}}),
            "VALIDATION_FAILED",
            "props.overrides.box.opacity",
        ),
        (
            json!({"overrides":{"box":{"layout":{"mode":"row"}}}}),
            "VALIDATION_FAILED",
            "props.overrides.box.layout",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let error = p
            .apply_batch(request(
                &p,
                1,
                &format!("bad{i}"),
                vec![
                    Operation::UpdateNode {
                        merge: false,
                        id: "label".into(),
                        props: json!({"text":"must rollback"}),
                    },
                    Operation::UpdateNode {
                        merge: false,
                        id: "one".into(),
                        props: patch,
                    },
                ],
            ))
            .unwrap_err();
        assert_eq!(error.code, code, "{error:?}");
        assert_eq!(error.field.as_deref(), Some(field), "{error:?}");
        assert_eq!(p.snapshot().unwrap().nodes, before.nodes);
        assert_eq!(p.snapshot().unwrap().revision, 1);
    }
    assert_eq!(
        resolved_expanded_nodes(&before, "unknown")
            .unwrap_err()
            .code,
        "UNSUPPORTED_THEME"
    );
}

fn update(id: &str, merge: bool, props: Value) -> Operation {
    Operation::UpdateNode {
        merge,
        id: id.into(),
        props,
    }
}

#[test]
fn a_dash_override_merges_into_the_master_stroke_and_needs_one_width() {
    let (_temp, _store, p) = setup();
    p.apply_batch(request(&p, 0, "fixture", schemes::fixture()))
        .unwrap();
    let dash = json!({"overrides":{"box":{"stroke":{"dash":[4,2]}}}});
    p.apply_batch(request(&p, 1, "dash", vec![update("one", true, dash)]))
        .unwrap();
    let nodes = resolved_expanded_nodes(&p.snapshot().unwrap(), "default").unwrap();
    assert_eq!(
        props(&nodes, "one/box")["stroke"],
        json!({"color":"#f00","width":2,"align":"center","dash":[4,2]})
    );
    // The master may not move to per-side widths while an instance dashes the stroke.
    let sides = json!({"stroke":{"width":[1,2]}});
    let e = p
        .apply_batch(request(&p, 2, "sides", vec![update("box", true, sides)]))
        .unwrap_err();
    assert_eq!(e.code, "VALIDATION_FAILED", "{e:?}");
    assert_eq!(e.field.as_deref(), Some("props.overrides.box.stroke.dash"));
    assert!(e.message.contains("one width"), "{}", e.message);

    // A dashed master stroke; an override dash:null removes the dash on that instance.
    let (_temp, _store, p) = setup();
    p.apply_batch(request(&p, 0, "fixture", schemes::fixture()))
        .unwrap();
    let mut one = props(&p.snapshot().unwrap().nodes, "one").clone();
    one["overrides"]["box"]["stroke"]["dash"] = Value::Null;
    let ops = vec![
        update("box", true, json!({"stroke":{"dash":[6,3]}})),
        update("one", false, one),
    ];
    p.apply_batch(request(&p, 1, "null", ops)).unwrap();
    let nodes = resolved_expanded_nodes(&p.snapshot().unwrap(), "default").unwrap();
    assert!(
        props(&nodes, "one/box")["stroke"]["dash"].is_null(),
        "solid on this instance"
    );
    assert_eq!(props(&nodes, "two/box")["stroke"]["dash"], json!([6, 3]));
}

/// A merge write deletes a `null`, so `dash: []` is how an override clears a master dash.
#[test]
fn an_empty_dash_override_clears_a_master_dash_through_a_merge_write() {
    let (_temp, _store, p) = setup();
    p.apply_batch(request(&p, 0, "fixture", schemes::fixture()))
        .unwrap();
    let ops = vec![
        update("box", true, json!({"stroke":{"dash":[6,3]}})),
        update(
            "one",
            true,
            json!({"overrides":{"box":{"stroke":{"dash":[]}}}}),
        ),
    ];
    p.apply_batch(request(&p, 1, "empty", ops)).unwrap();
    let snapshot = p.snapshot().unwrap();
    assert_eq!(
        props(&snapshot.nodes, "one")["overrides"]["box"]["stroke"],
        json!({"color":"#f00","dash":[]})
    );
    let nodes = resolved_expanded_nodes(&snapshot, "default").unwrap();
    assert_eq!(props(&nodes, "one/box")["stroke"]["dash"], json!([]));
    assert_eq!(props(&nodes, "two/box")["stroke"]["dash"], json!([6, 3]));
    // The same write with `dash: null` deletes the key: the instance stays dashed.
    let null = json!({"overrides":{"box":{"stroke":{"dash":null}}}});
    p.apply_batch(request(&p, 2, "null", vec![update("two", true, null)]))
        .unwrap();
    let nodes = resolved_expanded_nodes(&p.snapshot().unwrap(), "default").unwrap();
    assert_eq!(props(&nodes, "two/box")["stroke"]["dash"], json!([6, 3]));
}

/// A stroke list replaces the master stroke whole; an object over a master list replaces
/// the list (so it needs its own color); `[]` clears every stroke on that instance.
#[test]
fn stroke_list_overrides_replace_the_master_stroke_whole() {
    let (_temp, _store, p) = setup();
    p.apply_batch(request(&p, 0, "fixture", schemes::fixture()))
        .unwrap();
    let list = json!([{"color":"#000"},{"color":"#0f0","width":3,"align":"outside"}]);
    let ops = vec![
        update("one", true, json!({"overrides":{"box":{"stroke":list}}})),
        update("two", true, json!({"overrides":{"box":{"stroke":[]}}})),
    ];
    p.apply_batch(request(&p, 1, "lists", ops)).unwrap();
    let nodes = resolved_expanded_nodes(&p.snapshot().unwrap(), "default").unwrap();
    assert_eq!(props(&nodes, "one/box")["stroke"], list);
    assert_eq!(props(&nodes, "two/box")["stroke"], json!([]));

    let (_temp, _store, p) = setup();
    p.apply_batch(request(&p, 0, "fixture", schemes::fixture()))
        .unwrap();
    let mut one = props(&p.snapshot().unwrap().nodes, "one").clone();
    one["overrides"]["box"]["stroke"] = json!({"dash":[4,2]});
    let ops = vec![
        update("box", true, json!({"stroke":list})),
        update("one", false, one.clone()),
    ];
    let e = p.apply_batch(request(&p, 1, "no-color", ops)).unwrap_err();
    assert_eq!(
        e.field.as_deref(),
        Some("props.overrides.box.stroke.color"),
        "{e:?}"
    );
    one["overrides"]["box"]["stroke"] = json!({"color":"#00f"});
    let ops = vec![
        update("box", true, json!({"stroke":list})),
        update("one", false, one),
    ];
    p.apply_batch(request(&p, 1, "object", ops)).unwrap();
    let nodes = resolved_expanded_nodes(&p.snapshot().unwrap(), "default").unwrap();
    assert_eq!(props(&nodes, "one/box")["stroke"], json!({"color":"#00f"}));
    assert_eq!(props(&nodes, "two/box")["stroke"], list);
}
