//! Paint props through states, instance overrides, themes and bundle export/import.
mod common;
use common::*;
use fagent_storage::*;
use serde_json::json;
#[test]
fn state_paint_and_state_shadow_are_validated_with_state_paths() {
    let (_t, _s, p) = setup();
    p.apply_batch(request(&p, 0, "init", initial())).unwrap();
    let bad =
        json!({"states":{"hover":{"fill":{"type":"linear","stops":[[0.8,"#fff"],[0.2,"#000"]]}}}});
    let e = p
        .apply_batch(request(
            &p,
            1,
            "state-grad",
            vec![Operation::UpdateNode {
                merge: false,
                id: "rect".into(),
                props: bad,
            }],
        ))
        .unwrap_err();
    assert_eq!(
        e.field.as_deref(),
        Some("props.states.hover.fill.stops[1]"),
        "{e:?}"
    );
    // A state shadow is validated like the base prop, with the state path in front.
    for (props, field) in [
        (
            json!({"states":{"hover":{"shadow":[{"blur":1001,"color":"#000"}]}}}),
            "props.states.hover.shadow[0].blur",
        ),
        (
            json!({"states":{"hover":{"shadow":{"tokenId":"x"}}}}),
            "props.states.hover.shadow",
        ),
        (
            json!({"states":{"hover":{"shadow":null}}}),
            "props.states.hover.shadow",
        ),
        (
            json!({"states":{"focus":{"shadow":[{"color":{"tokenId":"missing"}}]}}}),
            "props.states.focus.shadow[0].color",
        ),
    ] {
        let e = p
            .apply_batch(request(
                &p,
                1,
                "state-shadow",
                vec![Operation::UpdateNode {
                    merge: false,
                    id: "rect".into(),
                    props,
                }],
            ))
            .unwrap_err();
        assert_eq!(e.field.as_deref(), Some(field), "{e:?}");
    }
    // Text has no box, so its states offer no shadow, like its resting props.
    let e = p
        .apply_batch(request(
            &p,
            1,
            "text-state-shadow",
            vec![Operation::UpdateNode {
                merge: true,
                id: "text".into(),
                props: json!({"states":{"focus":{"shadow":[{"color":"#000"}]}}}),
            }],
        ))
        .unwrap_err();
    assert_eq!(e.field.as_deref(), Some("props.states.focus.shadow"));
    let allowed = e.node.as_ref().and_then(|c| c.allowed_keys.clone());
    assert_eq!(
        allowed,
        Some(
            ["fill", "opacity", "radius", "effects"]
                .map(String::from)
                .to_vec()
        )
    );
    assert!(
        e.message.contains("requires a frame") && e.message.contains("wrap text in a frame"),
        "{}",
        e.message
    );
    let ok = json!({"states":{"pressed":{"radius":[2,6],"fill":{"type":"radial","center":[0.5,0],"stops":[[0,"#fff"],[1,"#0000"]]}}}});
    p.apply_batch(request(
        &p,
        1,
        "state-ok",
        vec![Operation::UpdateNode {
            merge: false,
            id: "rect".into(),
            props: ok,
        }],
    ))
    .unwrap();
}
#[test]
fn instance_gradient_overrides_resolve_per_theme_and_bundle_roundtrips_paint() {
    let (_t, store, p) = setup();
    let mut ops = initial();
    ops.push(Operation::UpsertToken {
        token: Token {
            id: "ink".into(),
            name: "ink".into(),
            token_type: "color".into(),
            value: json!({"default":"#6366f1","themes":{"night":"#eeeeee"}}),
        },
    });
    ops.push(create("master",NodeKind::Frame,Some("page"),json!({"component":{"name":"Card"},"width":120,"height":60,"radius":[12,4],"shadow":[{"y":4,"blur":12,"color":{"tokenId":"ink"}},{"inset":true,"spread":1,"color":"#fff3"}],"stroke":{"color":["#000","#fff"],"width":[1,2]},"layout":{"mode":"free"},"states":{"focus":{"shadow":[{"y":8,"color":{"tokenId":"ink"}}]}}})));
    ops.push(create(
        "chip",
        NodeKind::Rectangle,
        Some("master"),
        json!({"width":40,"height":20,"fill":"#fff","radius":[8,0,8,0]}),
    ));
    let grad = json!({"type":"linear","angle":90,"stops":[[0,{"tokenId":"ink"}],[1,"#0000"]]});
    ops.push(create(
        "one",
        NodeKind::Instance,
        Some("frame"),
        json!({"componentId":"master","overrides":{"chip":{"fill":grad,"states":{"focus":{"shadow":[{"spread":2,"color":{"tokenId":"ink"}}]}}}}}),
    ));
    p.apply_batch(request(&p, 0, "inst", ops)).unwrap();
    let snapshot = p.snapshot().unwrap();
    let find = |nodes: &[Node], id: &str| nodes.iter().find(|n| n.id == id).unwrap().clone();
    let night = resolved_expanded_nodes(&snapshot, "night").unwrap();
    let chip = find(&night, "one/chip");
    assert_eq!(
        chip.props["fill"]["stops"],
        json!([[0, "#eeeeee"], [1, "#0000"]])
    );
    assert_eq!(chip.props["radius"], json!([8, 0, 8, 0]));
    assert_eq!(find(&night, "one").props["shadow"][0]["color"], "#eeeeee");
    // State shadow tokens resolve per theme on the master root and through an override.
    for (theme, ink) in [("default", "#6366f1"), ("night", "#eeeeee")] {
        let nodes = resolved_expanded_nodes(&snapshot, theme).unwrap();
        let focus = |id: &str| find(&nodes, id).props["states"]["focus"]["shadow"].clone();
        assert_eq!(focus("one"), json!([{"y":8,"color":ink}]));
        assert_eq!(focus("one/chip"), json!([{"spread":2,"color":ink}]));
    }
    let bad = json!({"componentId":"master","overrides":{"chip":{"fill":{"type":"mesh","stops":[[0,"#fff"],[1,"#000"]]}}}});
    let e = p
        .apply_batch(request(
            &p,
            1,
            "bad-override",
            vec![Operation::UpdateNode {
                merge: false,
                id: "one".into(),
                props: bad,
            }],
        ))
        .unwrap_err();
    assert_eq!(
        e.field.as_deref(),
        Some("props.overrides.chip.fill.type"),
        "{e:?}"
    );
    p.apply_batch(request(
        &p,
        1,
        "shadow-override",
        vec![Operation::UpdateNode {
            merge: false,
            id: "one".into(),
            props: json!({"overrides":{"chip":{"fill":grad,"shadow":[]}}}),
        }],
    ))
    .unwrap();
    let snapshot = p.snapshot().unwrap();
    assert_eq!(snapshot.revision, 2);
    assert_eq!(
        find(
            &resolved_expanded_nodes(&snapshot, "night").unwrap(),
            "one/chip"
        )
        .props["shadow"],
        json!([])
    );
    let bundle = p.export_bundle().unwrap();
    let imported = store
        .import_bundle("copy", &bundle.bytes)
        .unwrap()
        .snapshot()
        .unwrap();
    assert_eq!(imported.nodes, snapshot.nodes);
    assert_eq!(
        find(&imported.nodes, "master").props["radius"],
        json!([12, 4])
    );
    assert_eq!(
        find(
            &resolved_expanded_nodes(&imported, "night").unwrap(),
            "one/chip"
        )
        .props["fill"],
        chip.props["fill"]
    );
}
