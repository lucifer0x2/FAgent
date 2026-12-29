//! Long dash patterns, their caps and where they begin, on boxes and vectors, and the paint and
//! shadows of a vector (Task 65, P5): what each takes, tokens per theme, states, instances and merge
//! writes.
#[allow(dead_code)]
mod fixture_support;
use fagent_scene_input::{validate::Candidate, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

const CHECK: &str = "M20 6 9 17l-5-5";

/// The icon `check` in the frame `icons`, and the frame `bar`, which has the theme `night`.
fn project() -> Snapshot {
    let mut snapshot = fixture(0, 0);
    let token = |id: &str, kind: &str, value: Value| {
        serde_json::from_value(json!({"id":id,"name":id,"type":kind,"value":value})).unwrap()
    };
    snapshot.tokens.extend([
        token(
            "ink",
            "color",
            json!({"default":"#111111","themes":{"night":"#eeeeee80"}}),
        ),
        token(
            "edge",
            "dimension",
            json!({"default":1,"themes":{"night":3}}),
        ),
        token("away", "number", json!(-2)),
    ]);
    let style = |id: &str, value: Value| {
        serde_json::from_value(json!({"id":id,"name":id,"kind":"fill","value":value})).unwrap()
    };
    snapshot.styles.extend([
        style("dusk", sweep(json!({"tokenId":"ink"}))),
        style("plain", json!("#123456")),
    ]);
    let icon = json!({"component":{"name":"check"},"path":CHECK,
        "stroke":{"color":"#111111","width":2,"dash":[4,2,1,2],"dashOffset":1}});
    let bar = json!({"width":390,"height":56,"theme":"night"});
    snapshot.nodes.extend([
        node(
            "icons",
            NodeKind::Frame,
            Some("library"),
            json!({"width":390,"height":56}),
        ),
        node("check", NodeKind::Vector, Some("icons"), icon),
        node("home", NodeKind::Page, None, json!({})),
        node("bar", NodeKind::Frame, Some("home"), bar),
    ]);
    snapshot
}

fn sweep(first: Value) -> Value {
    json!({"type":"linear","angle":90,"stops":[[0,first],[1,"#fff"]]})
}

fn create(kind: NodeKind, props: Value) -> Operation {
    Operation::CreateNode {
        id: "it".into(),
        kind,
        parent_id: Some("bar".into()),
        props,
        index: None,
    }
}

fn icon(look: &Value) -> Operation {
    let mut props = json!({ "path": CHECK });
    let look = look.as_object().unwrap().clone();
    props.as_object_mut().unwrap().extend(look);
    create(NodeKind::Vector, props)
}

fn boxed(look: &Value) -> Operation {
    create(NodeKind::Rectangle, look.clone())
}

fn used(look: &Value) -> Operation {
    let mut props = look.clone();
    props["componentId"] = json!("check");
    create(NodeKind::Instance, props)
}

fn after(ops: &[Operation]) -> Result<Snapshot> {
    let mut snapshot = project();
    let mut candidate = Candidate::from_snapshot(&snapshot);
    for op in ops {
        candidate.apply(op, &mut BTreeSet::new())?;
    }
    candidate.validate()?;
    snapshot.nodes = candidate.nodes.into_values().collect();
    Ok(snapshot)
}

/// The props of `it`, resolved in the theme `night`.
fn resolved(ops: &[Operation]) -> Value {
    let snapshot = after(ops).unwrap_or_else(|e| panic!("{ops:?}: {e:?}"));
    let nodes = resolved_expanded_nodes(&snapshot, "default").unwrap();
    nodes.into_iter().find(|n| n.id == "it").unwrap().props
}

#[test]
fn strokes_and_shadows_are_taken_as_written() {
    for look in [
        json!({"stroke":{"color":"#000","dash":[4,2],"dashOffset":-1.5,"cap":"round"}}),
        json!({"stroke":{"color":"#000","dash":[6,2,1,2,1,2,1,3],"cap":"square"}}),
        // A state or an override may take the dash away and leave the rest.
        json!({"stroke":{"color":"#000","dash":[],"dashOffset":3,"cap":"butt"}}),
    ] {
        for op in [boxed(&look), icon(&look)] {
            assert_eq!(resolved(&[op])["stroke"], look["stroke"]);
        }
    }
    let list = json!({"stroke":[{"color":"#000"},{"color":"#fff","dash":[4,2,1,2],"cap":"round"}]});
    assert_eq!(resolved(&[boxed(&list)])["stroke"], list["stroke"]);
    for look in [
        json!({"stroke":{"color":sweep(json!("#000")),"width":2,"join":"miter","miterLimit":10}}),
        json!({"stroke":{"color":{"type":"conic","stops":[[0,"#000"],[1,"#fff"]]}},
            "path":[{"d":CHECK},{"d":CHECK,"stroke":{"color":"#f00"}},{"d":CHECK,"stroke":{"width":3}}]}),
        json!({"shadow":[{"y":2,"blur":4,"color":"#0008"},{"color":"#f00"},
            {"x":-3,"color":"#0f0","spread":0,"inset":false},{"color":"#00f"}]}),
        json!({"shadow":[{"color":"#000","blendMode":"multiply"}]}),
        json!({"stroke":{"color":{"type":"solid","color":"#fff","opacity":0.5}}}),
        json!({"shadow":[]}),
    ] {
        let props = resolved(&[icon(&look)]);
        for (key, value) in look.as_object().unwrap() {
            assert_eq!(&props[key], value);
        }
    }
}

#[test]
fn mistakes_name_their_place() {
    let paint = sweep(json!("#000"));
    let hollow = json!({"type":"linear","stops":[[0,"#000"]]});
    let five: Vec<_> = (0..5).map(|_| json!({"color":"#000"})).collect();
    let stroke = |more: Value| {
        let mut stroke = json!({"color":"#000"});
        let more = more.as_object().unwrap().clone();
        stroke.as_object_mut().unwrap().extend(more);
        json!({ "stroke": stroke })
    };
    let icons = [
        (
            stroke(json!({"dash":[4,2,1]})),
            "stroke.dash",
            "4 such pairs",
        ),
        (
            stroke(json!({"color":hollow})),
            "stroke.color.stops",
            "2 to 16",
        ),
        (
            stroke(json!({"color":{"type":"plaid"}})),
            "stroke.color.type",
            "one of solid, linear",
        ),
        (
            stroke(json!({"color":{"styleId":"gone"}})),
            "stroke.color",
            "gone",
        ),
        (json!({"shadow":five}), "shadow", "A vector takes up to 4"),
        (
            json!({"shadow":[{"color":"#000"},{"color":"#000","spread":2}]}),
            "shadow[1].spread",
            "follows its paths",
        ),
        (
            json!({"shadow":[{"color":"#000","showBehind":true}]}),
            "shadow[0].showBehind",
            "behind the paths",
        ),
        (
            json!({"shadow":[{"color":"#000","blendMode":"glow"}]}),
            "shadow[0].blendMode",
            "",
        ),
        (
            json!({"shadow":[{"color":"#000","inset":true}]}),
            "shadow[0].inset",
            "on a frame around it",
        ),
    ];
    for (look, field, says) in icons {
        for state in [false, true] {
            let (look, prefix) = match state {
                true => (json!({"states":{"hover":look}}), "props.states.hover."),
                false => (look.clone(), ""),
            };
            let error = after(&[icon(&look)]).unwrap_err();
            let at = error.field.unwrap_or_default();
            // At rest a stroke of a vector is named from `props` on.
            let named = at == format!("{prefix}{field}") || at == format!("props.{field}");
            assert!(named, "{look}: {at}");
            assert!(error.message.contains(says), "{look}: {}", error.message);
        }
    }
    // An entry is solid, whatever the vector has.
    for (color, says) in [
        (paint.clone(), "The stroke of an entry is solid"),
        (json!({"styleId":"dusk"}), "solid color"),
    ] {
        let look = json!({"stroke":{"color":paint},"path":[{"d":CHECK,"stroke":{"color":color}}]});
        let error = after(&[icon(&look)]).unwrap_err();
        assert_eq!(error.field.as_deref(), Some("props.path[0].stroke.color"));
        assert!(error.message.contains(says), "{}", error.message);
    }
    for (look, field, says) in [
        (
            stroke(json!({"dash":[4,2,0,2]})),
            "stroke.dash",
            "greater than 0",
        ),
        (
            stroke(json!({"dash":[1,1,1,1,1,1,1,1,1,1]})),
            "stroke.dash",
            "up to 4",
        ),
        (
            stroke(json!({"cap":"flat"})),
            "stroke.cap",
            "butt, round, square",
        ),
        (
            stroke(json!({"dashOffset":"2"})),
            "stroke.dashOffset",
            "in px",
        ),
        (
            stroke(json!({"miterLimit":4})),
            "stroke.miterLimit",
            "its radius",
        ),
        (stroke(json!({"join":"round"})), "stroke.join", "its radius"),
        (
            json!({"stroke":[{"color":"#000"},{"color":"#000","cap":1}]}),
            "stroke[1].cap",
            "butt",
        ),
        (
            json!({"stroke":{"color":"#000","width":[1,2],"dash":[4,2,1,2]}}),
            "stroke.dash",
            "one width",
        ),
    ] {
        let error = after(&[boxed(&look)]).unwrap_err();
        assert_eq!(error.field.as_deref(), Some(field), "{look}: {error:?}");
        assert!(error.message.contains(says), "{look}: {}", error.message);
    }
    // Glyphs have no dashes, and so no ends of them.
    for key in ["cap", "dashOffset"] {
        let value = if key == "cap" {
            json!("round")
        } else {
            json!(2)
        };
        let text = json!({"text":"a","styleId":"copy","stroke":{"color":"#000",(key):value}});
        let error = after(&[create(NodeKind::Text, text)]).unwrap_err();
        assert_eq!(error.field, Some(format!("stroke.{key}")));
    }
}

#[test]
fn tokens_and_styles_resolve_in_the_theme_of_the_vector() {
    let shadow =
        json!([{"x":{"tokenId":"away"},"blur":{"tokenId":"edge"},"color":{"tokenId":"ink"}}]);
    let look = json!({"stroke":{"color":{"styleId":"dusk"},"width":{"tokenId":"edge"}},"shadow":shadow,
        "states":{"hover":{"stroke":{"color":{"styleId":"plain"}}},
            "focus":{"stroke":{"color":sweep(json!({"tokenId":"ink"}))},"shadow":shadow}}});
    let props = resolved(&[icon(&look)]);
    let dusk = sweep(json!("#eeeeee80"));
    let cast = json!([{"x":-2,"blur":3,"color":"#eeeeee80"}]);
    assert_eq!(props["stroke"], json!({"color":dusk,"width":3}));
    assert_eq!(props["shadow"], cast);
    // From a paint to one color, key by key.
    assert_eq!(
        props["states"],
        json!({"hover":{"stroke":{"color":"#123456","width":3}},
            "focus":{"stroke":{"color":dusk,"width":3},"shadow":cast}})
    );
}

/// AC: an icon as a component, whose stroke an instance changes.
#[test]
fn an_instance_changes_the_stroke_and_the_shadow_of_its_icon() {
    let paint = sweep(json!("#000"));
    let shadow = json!([{"y":2,"color":"#000"}]);
    let own = json!({"stroke":{"color":paint},"shadow":shadow,
        "states":{"hover":{"stroke":{"color":"#ff0000"},"shadow":[]}}});
    let props = resolved(&[used(&own)]);
    let of = |color: &Value| json!({"color":color,"width":2,"dash":[4,2,1,2],"dashOffset":1});
    assert_eq!(props["stroke"], of(&paint));
    assert_eq!(props["shadow"], shadow);
    assert_eq!(props["states"]["hover"]["stroke"], of(&json!("#ff0000")));
    assert_eq!(props["states"]["hover"]["shadow"], json!([]));
    // A list replaces another one, whatever its length.
    let props = resolved(&[used(&json!({"stroke":{"dash":[3,1]}}))]);
    assert_eq!(props["stroke"]["dash"], json!([3, 1]));
}

#[test]
fn a_merge_write_replaces_a_paint_and_a_pattern_as_a_whole() {
    let first = icon(&json!({"stroke":{"color":sweep(json!("#000")),"dash":[4,2,1,2],"width":3}}));
    let patch = |stroke: Value| Operation::UpdateNode {
        merge: true,
        id: "it".into(),
        props: json!({ "stroke": stroke }),
    };
    let stroke = |ops: &[Operation]| {
        let snapshot = after(ops).unwrap();
        let it = snapshot.nodes.iter().find(|n| n.id == "it").unwrap();
        it.props["stroke"].clone()
    };
    let conic = json!({"type":"conic","stops":[[0,"#000"],[1,"#fff"]]});
    let to_conic = patch(json!({"color":conic,"dash":[2,2]}));
    let done = [first, to_conic, patch(json!({"dash":null,"cap":"butt"}))];
    assert_eq!(
        stroke(&done[..2]),
        json!({"color":conic,"dash":[2,2],"width":3})
    );
    assert_eq!(stroke(&done), json!({"color":conic,"width":3,"cap":"butt"}));
}
