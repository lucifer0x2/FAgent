mod common;
use common::*;
use fagent_storage::*;
use serde_json::{json, Value};

fn style(id: &str, extra: Value) -> Operation {
    let mut value = json!({"fontId":"font_bundled","fontSize":14,"lineHeight":20});
    value
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    Operation::UpsertStyle {
        style: Style {
            id: id.into(),
            name: id.into(),
            kind: "text".into(),
            value,
        },
    }
}
fn token(value: Value) -> Operation {
    Operation::UpsertToken {
        token: Token {
            id: "tracking".into(),
            name: "tracking".into(),
            token_type: "number".into(),
            value,
        },
    }
}

#[test]
fn typography_survives_style_theme_instance_snapshot_and_bundle() {
    let (_temp, store, p) = setup();
    let mut ops = vec![
        token(json!({"default":-0.5,"themes":{"wide":2.25}})),
        style(
            "type",
            json!({"letterSpacing":{"tokenId":"tracking"},"textWrap":"nowrap","textAlign":"center","textDecoration":"underline","textTransform":"uppercase"}),
        ),
        style(
            "alternate",
            json!({"textAlign":"right","textTransform":"capitalize","textDecoration":"line-through","letterSpacing":0}),
        ),
    ];
    ops.extend(initial());
    ops.extend([
        create(
            "master",
            NodeKind::Frame,
            Some("page"),
            json!({"component":{"name":"Title"},"width":200,"height":80}),
        ),
        create(
            "label",
            NodeKind::Text,
            Some("master"),
            json!({"text":"Straße crème brûlée","styleId":"type"}),
        ),
        create(
            "one",
            NodeKind::Instance,
            Some("frame"),
            json!({"componentId":"master"}),
        ),
        create(
            "two",
            NodeKind::Instance,
            Some("frame"),
            json!({"componentId":"master","overrides":{"label":{"styleId":"alternate"}}}),
        ),
    ]);
    p.apply_batch(request(&p, 0, "type", ops)).unwrap();
    let before = p.snapshot().unwrap();
    for (theme, spacing) in [("default", -0.5), ("wide", 2.25)] {
        let resolved = resolved_expanded_nodes(&before, theme).unwrap();
        let props = |id| &resolved.iter().find(|n| n.id == id).unwrap().props;
        assert_eq!(props("one/label")["letterSpacing"], spacing);
        assert_eq!(props("one/label")["text"], "Straße crème brûlée");
        assert_eq!(props("one/label")["textWrap"], "nowrap");
        assert_eq!(props("one/label")["textTransform"], "uppercase");
        assert_eq!(props("two/label")["letterSpacing"], 0);
        assert_eq!(props("two/label")["textAlign"], "right");
        assert_eq!(props("two/label")["textDecoration"], "line-through");
    }
    let copy = store
        .import_bundle("copy", &p.export_bundle().unwrap().bytes)
        .unwrap()
        .snapshot()
        .unwrap();
    assert_eq!(before.nodes, copy.nodes);
    assert_eq!(before.styles, copy.styles);
    assert_eq!(before.tokens, copy.tokens);
    assert_eq!(p.snapshot().unwrap(), before);
}

#[test]
fn invalid_text_values_and_late_token_branches_rollback_atomically() {
    let (_temp, _store, p) = setup();
    p.apply_batch(request(&p, 0, "initial", initial())).unwrap();
    let before = p.snapshot().unwrap();
    for extra in [
        json!({"letterSpacing":"0.1em"}),
        json!({"letterSpacing":1001}),
        json!({"letterSpacing":-1001}),
        json!({"textWrap":true}),
        json!({"textWrap":"balance"}),
        json!({"textAlign":"justify"}),
        json!({"textDecoration":"underline line-through"}),
        json!({"textTransform":"titlecase"}),
    ] {
        for operation in [
            Operation::UpdateNode {
                merge: false,
                id: "text".into(),
                props: extra.clone(),
            },
            style("bad", extra),
        ] {
            let result = p.apply_batch(request(
                &p,
                1,
                "invalid",
                vec![
                    Operation::UpdateNode {
                        merge: false,
                        id: "rect".into(),
                        props: json!({"name":"must rollback"}),
                    },
                    operation,
                ],
            ));
            assert_eq!(result.unwrap_err().code, "VALIDATION_FAILED");
            assert_eq!(p.snapshot().unwrap(), before);
        }
    }
    let result = p.apply_batch(request(
        &p,
        1,
        "branch",
        vec![
            token(json!({"default":0,"themes":{"bad":1001}})),
            style("branch", json!({"letterSpacing":{"tokenId":"tracking"}})),
        ],
    ));
    assert!(result.is_err());
    assert_eq!(p.snapshot().unwrap(), before);
    let bad_state = Operation::UpdateNode {
        merge: false,
        id: "text".into(),
        props: json!({"states":{"hover":{"letterSpacing":1}}}),
    };
    assert!(p
        .apply_batch(request(&p, 1, "state", vec![bad_state]))
        .is_err());
    assert_eq!(p.snapshot().unwrap(), before);
}

fn set_props(id: &str, props: Value) -> Operation {
    Operation::UpdateNode {
        merge: true,
        id: id.into(),
        props,
    }
}

#[test]
fn max_lines_and_text_overflow_validate_on_nodes_and_overrides_only() {
    let (_temp, _store, p) = setup();
    p.apply_batch(request(&p, 0, "initial", initial())).unwrap();
    let mut revision = 1;
    for valid in [
        json!({"maxLines":1}),
        json!({"maxLines":10000,"textOverflow":"ellipsis"}),
        json!({"textOverflow":"clip"}),
        json!({"textOverflow":"ellipsis"}),
    ] {
        let key = format!("valid{revision}");
        p.apply_batch(request(&p, revision, &key, vec![set_props("text", valid)]))
            .unwrap();
        revision += 1;
    }
    let before = p.snapshot().unwrap();
    let attempt = std::cell::Cell::new(0);
    let rejected = |op: Operation, message: &str| {
        attempt.set(attempt.get() + 1);
        let error = p
            .apply_batch(request(
                &p,
                revision,
                &format!("invalid{}", attempt.get()),
                vec![set_props("rect", json!({"name":"must rollback"})), op],
            ))
            .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        assert!(error.message.contains(message), "{}", error.message);
        assert_eq!(p.snapshot().unwrap(), before);
    };
    for bad in [
        json!(0),
        json!(-1),
        json!(1.5),
        json!("2"),
        json!(10001),
        json!({"tokenId":"tracking"}),
    ] {
        rejected(
            set_props("text", json!({"maxLines":bad})),
            "maxLines must be an integer from 1 to 10000",
        );
    }
    rejected(
        set_props("text", json!({"textOverflow":"fade"})),
        "textOverflow must be clip or ellipsis",
    );
    for key in [json!({"maxLines":2}), json!({"textOverflow":"ellipsis"})] {
        rejected(
            style("clamped", key.clone()),
            "Unsupported text style property",
        );
        rejected(set_props("rect", key), "");
    }
    p.apply_batch(request(
        &p,
        revision,
        "override",
        vec![
            create(
                "master",
                NodeKind::Frame,
                Some("page"),
                json!({"component":{"name":"Card"},"width":200,"height":80}),
            ),
            create(
                "label",
                NodeKind::Text,
                Some("master"),
                json!({"text":"Title","fontId":"font_bundled","fontSize":14,"lineHeight":20}),
            ),
            create(
                "card",
                NodeKind::Instance,
                Some("frame"),
                json!({"componentId":"master","overrides":{"label":{"maxLines":2,"textOverflow":"ellipsis"}}}),
            ),
        ],
    ))
    .unwrap();
    let resolved = resolved_expanded_nodes(&p.snapshot().unwrap(), "default").unwrap();
    let label = &resolved
        .iter()
        .find(|n| n.id == "card/label")
        .unwrap()
        .props;
    assert_eq!(
        (&label["maxLines"], &label["textOverflow"]),
        (&json!(2), &json!("ellipsis"))
    );
}
