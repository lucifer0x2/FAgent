//! Fill, stroke and shadow of a text, and strokes with a paint: what each takes, tokens per theme,
//! styles, states, overrides and merge writes.
#[allow(dead_code)]
mod fixture_support;
use fagent_scene_input::{validate::Candidate, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn project() -> Snapshot {
    let mut snapshot = fixture(1, 0);
    let add = |value: Value| serde_json::from_value(value).unwrap();
    snapshot.tokens.extend([
        add(json!({"id":"ink","name":"Ink","type":"color",
            "value":{"default":"#111111","themes":{"night":"#eeeeee80"}}})),
        add(json!({"id":"edge","name":"Edge","type":"dimension",
            "value":{"default":1,"themes":{"night":3}}})),
        add(json!({"id":"away","name":"Away","type":"number","value":-2})),
    ]);
    let style = |id: &str, kind: &str, value: Value| {
        serde_json::from_value(json!({"id":id,"name":id,"kind":kind,"value":value})).unwrap()
    };
    snapshot.styles.extend([
        style("dusk", "fill", sweep(json!({"tokenId":"ink"}))),
        style("plain", "fill", json!("#123456")),
    ]);
    snapshot
}

fn sweep(first: Value) -> Value {
    json!({"type":"linear","angle":90,"stops":[[0,first],[1,"#fff"]]})
}

fn after(ops: &[Operation]) -> Result<Snapshot> {
    let mut snapshot = project();
    let mut candidate = Candidate::from_snapshot(&snapshot);
    for op in ops {
        candidate.apply(op, &mut BTreeSet::new())?;
    }
    candidate.validate()?;
    snapshot.nodes = candidate.nodes.into_values().collect();
    snapshot.styles = candidate.styles.into_values().collect();
    Ok(snapshot)
}

fn text(look: &Value) -> Operation {
    let mut props = json!({"text":"Direct","styleId":"copy"});
    let look = look.as_object().unwrap().clone();
    props.as_object_mut().unwrap().extend(look);
    update("text0", props)
}

fn resolved(snapshot: &Snapshot, id: &str) -> Value {
    let nodes = resolved_expanded_nodes(snapshot, "default").unwrap();
    nodes.into_iter().find(|n| n.id == id).unwrap().props
}

#[test]
fn a_text_takes_paints_a_stroke_and_shadows_as_written() {
    for look in [
        json!({"fill":sweep(json!("#000"))}),
        json!({"stroke":{"color":"#000"}}),
        json!({"stroke":{"color":["#000","#000"],"width":[2,2],"align":"inside"}}),
        json!({"stroke":[{"color":sweep(json!("#000")),"width":0.5,"align":"center","dash":[]}]}),
        json!({"stroke":[]}),
        json!({"shadow":[{"y":2,"blur":4,"color":"#0008"},{"color":"#f00"},
            {"x":-3,"color":"#0f0","spread":0,"inset":false},{"color":"#00f"}]}),
        json!({"shadow":[]}),
    ] {
        let snapshot = after(&[text(&look)]).unwrap_or_else(|e| panic!("{look}: {e:?}"));
        let props = resolved(&snapshot, "text0");
        for (key, value) in look.as_object().unwrap() {
            assert_eq!(&props[key], value);
        }
    }
}

#[test]
fn an_error_says_what_text_cannot_have() {
    let two = json!([{"color":"#000"},{"color":"#fff"}]);
    let five: Vec<_> = (0..5).map(|_| json!({"color":"#000"})).collect();
    let hollow = json!({"type":"linear","stops":[[0,"#000"]]});
    for (look, field, says) in [
        (json!({"stroke":two}), "stroke", "one stroke"),
        (
            json!({"stroke":{"color":["#000","#fff"]}}),
            "stroke.color",
            "one color or one paint",
        ),
        (
            json!({"stroke":{"color":"#000","width":[1,2]}}),
            "stroke.width",
            "one width",
        ),
        (
            json!({"stroke":{"color":"#000","dash":[4,2]}}),
            "stroke.dash",
            "cannot be dashed",
        ),
        (
            json!({"stroke":{"color":hollow}}),
            "stroke.color.stops",
            "2 to 16",
        ),
        (json!({"fill":hollow}), "fill.stops", "2 to 16"),
        (json!({"shadow":five}), "shadow", "up to 4"),
        (
            json!({"shadow":[{"color":"#000"},{"color":"#000","spread":2}]}),
            "shadow[1].spread",
            "text-shadow",
        ),
        (
            json!({"shadow":[{"color":"#000","inset":true}]}),
            "shadow[0].inset",
            "text-shadow",
        ),
    ] {
        let error = after(&[text(&look)]).unwrap_err();
        assert_eq!(error.field.as_deref(), Some(field), "{look}: {error:?}");
        assert!(error.message.contains(says), "{look}: {}", error.message);
        // The same in a state, with its place in front.
        let error = after(&[text(&json!({"states":{"hover":look}}))]).unwrap_err();
        let expected = format!("props.states.hover.{field}");
        assert_eq!(
            error.field.as_deref(),
            Some(&*expected),
            "{look}: {error:?}"
        );
    }
}

#[test]
fn a_stroke_takes_one_paint_for_all_sides_of_a_box() {
    let boxed = |stroke: Value| update("child0", json!({"width":"fill","stroke":stroke}));
    let paint = sweep(json!("#000"));
    for stroke in [
        json!({"color":paint,"width":[1,2,3,4],"align":"outside"}),
        json!({"color":paint,"width":2,"dash":[4,2]}),
        json!([{"color":"#000"},{"color":paint}]),
    ] {
        let snapshot = after(&[boxed(stroke.clone())]).unwrap();
        assert_eq!(resolved(&snapshot, "child0")["stroke"], stroke);
    }
    for (stroke, field) in [
        (json!({"color":[paint,"#000"]}), "stroke.color"),
        (json!({"color":{"top":"#000"}}), "stroke.color"),
        (json!({"color":{"type":"plaid"}}), "stroke.color.type"),
        (
            json!([{"color":"#000"},{"color":sweep(json!("red"))}]),
            "stroke[1].color.stops[0]",
        ),
        (json!({"color":{"styleId":"gone"}}), "stroke.color"),
    ] {
        let error = after(&[boxed(stroke.clone())]).unwrap_err();
        assert_eq!(error.field.as_deref(), Some(field), "{stroke}: {error:?}");
    }
}

#[test]
fn tokens_and_styles_resolve_in_the_theme_of_the_node() {
    let look = json!({"fill":{"styleId":"dusk"},
        "stroke":{"color":{"styleId":"dusk"},"width":{"tokenId":"edge"}},
        "shadow":[{"x":{"tokenId":"away"},"blur":{"tokenId":"edge"},"color":{"tokenId":"ink"}}]});
    let snapshot = after(&[text(&look)]).unwrap();
    // `frame0` has the theme `night`.
    let props = resolved(&snapshot, "text0");
    let dusk = sweep(json!("#eeeeee80"));
    assert_eq!(props["fill"], dusk);
    assert_eq!(props["stroke"], json!({"color":dusk,"width":3}));
    assert_eq!(
        props["shadow"],
        json!([{"x":-2,"blur":3,"color":"#eeeeee80"}])
    );
    // A solid style stays one color.
    let look = json!({"stroke":{"color":{"styleId":"plain"}}});
    let props = resolved(&after(&[text(&look)]).unwrap(), "text0");
    assert_eq!(props["stroke"]["color"], "#123456");
}

#[test]
fn a_text_style_may_hold_a_gradient() {
    let value = json!({"fontId":"font","fontSize":20,"lineHeight":24,
        "fill":sweep(json!({"tokenId":"ink"}))});
    let style = |value: Value| Operation::UpsertStyle {
        style: serde_json::from_value(
            json!({"id":"title","name":"Title","kind":"text","value":value}),
        )
        .unwrap(),
    };
    let own = update("text0", json!({"text":"Direct","styleId":"title"}));
    let snapshot = after(&[style(value), own]).unwrap();
    let props = resolved(&snapshot, "text0");
    assert_eq!(props["fill"], sweep(json!("#eeeeee80")));
    let error = after(&[style(json!({"fill":{"type":"linear","stops":[]}}))]).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("fill.stops"));
}

#[test]
fn overrides_and_states_change_the_look_of_a_text() {
    let paint = sweep(json!("#000"));
    let label = update(
        "label",
        json!({"text":"Master","styleId":"copy","width":"fill",
            "stroke":{"color":"#111","width":2},"shadow":[{"color":"#000"}],
            "states":{"hover":{"stroke":{"color":paint}}}}),
    );
    let overrides = json!({"nested/label":{"fill":paint,"stroke":{"color":paint},"shadow":[],
        "states":{"hover":{"shadow":[{"color":"#fff"}]}}}});
    let placed = update(
        "instance0",
        json!({"componentId":"outer","width":"fill","overrides":overrides}),
    );
    let snapshot = after(&[label, placed]).unwrap();
    let props = resolved(&snapshot, "instance0/nested/label");
    assert_eq!(props["fill"], paint);
    // A stroke merges key by key, a list replaces.
    assert_eq!(props["stroke"], json!({"color":paint,"width":2}));
    assert_eq!(props["shadow"], json!([]));
    assert_eq!(
        props["states"]["hover"],
        json!({"stroke":{"color":paint},"shadow":[{"color":"#fff"}]})
    );
}

#[test]
fn a_merge_write_replaces_a_paint_as_a_whole() {
    let first = text(&json!({"stroke":{"color":{"tokenId":"ink"},"width":2}}));
    let paint = sweep(json!("#000"));
    let patch = Operation::UpdateNode {
        merge: true,
        id: "text0".into(),
        props: json!({"stroke":{"color":paint}}),
    };
    let snapshot = after(&[first, patch]).unwrap();
    let node = snapshot.nodes.iter().find(|n| n.id == "text0").unwrap();
    assert_eq!(node.props["stroke"], json!({"color":paint,"width":2}));
}

#[test]
fn a_page_takes_neither() {
    for (key, says) in [
        ("stroke", "on a node inside a frame"),
        (
            "shadow",
            "requires a frame, group, rectangle, text or image",
        ),
    ] {
        let error = after(&[update("page0", json!({key:[]}))]).unwrap_err();
        assert_eq!(error.field, Some(format!("props.{key}")));
        assert!(error.message.contains(says), "{}", error.message);
    }
}
