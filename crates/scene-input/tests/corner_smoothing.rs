//! `cornerSmoothing`: which nodes take it, what is refused, and what themes, states, instances and
//! merge writes make of it.
mod fixture_support;
use fagent_scene_input::{validate::Candidate, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Frame `card` on page `home`, a master `tile` with the box `face`, and a token of each type.
fn project() -> Snapshot {
    let mut snapshot = fixture(0, 0);
    let token = |id: &str, kind: &str, value: Value| {
        serde_json::from_value(json!({"id":id,"name":id,"type":kind,"value":value})).unwrap()
    };
    snapshot.tokens.extend([
        token(
            "smooth",
            "number",
            json!({"default":0.6,"themes":{"night":1}}),
        ),
        token("wide", "dimension", json!(24)),
    ]);
    let frame =
        |id: &str, parent: &str, props: Value| node(id, NodeKind::Frame, Some(parent), props);
    snapshot.nodes.extend([
        frame(
            "tile",
            "library",
            json!({"component":{"name":"Tile"},"width":80,"height":80}),
        ),
        node(
            "face",
            NodeKind::Rectangle,
            Some("tile"),
            json!({"width":60,"height":60,"radius":16,"cornerSmoothing":0.6}),
        ),
        node("home", NodeKind::Page, None, json!({})),
        frame(
            "card",
            "home",
            json!({"width":390,"height":200,"radius":24}),
        ),
    ]);
    snapshot
}

/// Applies `ops` and validates the result in full, as a commit does.
fn commit(ops: &[Operation]) -> Result<Snapshot> {
    let before = project();
    let mut candidate = Candidate::from_snapshot(&before);
    let mut changed = BTreeSet::new();
    for (index, op) in ops.iter().enumerate() {
        candidate.apply(op, &mut changed).map_err(|e| e.at(index))?;
    }
    candidate.validate()?;
    Ok(Snapshot {
        nodes: candidate.nodes.into_values().collect(),
        ..before
    })
}

fn create(id: &str, kind: NodeKind, props: Value) -> Operation {
    Operation::CreateNode {
        id: id.into(),
        kind,
        parent_id: Some("card".into()),
        props,
        index: None,
    }
}

/// A merge write.
fn merge(id: &str, props: Value) -> Operation {
    let mut write = update(id, props);
    if let Operation::UpdateNode { merge, .. } = &mut write {
        *merge = true;
    }
    write
}

/// The props of node `id` after `ops`, as a scene is computed from them.
fn resolved(ops: &[Operation], theme: &str, id: &str) -> Value {
    let nodes = resolved_expanded_nodes(&commit(ops).unwrap(), theme).unwrap();
    let node = nodes.into_iter().find(|n| n.id == id);
    node.unwrap_or_else(|| panic!("no {id}")).props
}

#[test]
fn boxes_and_images_take_a_part_of_one_or_a_number_token() {
    for value in [json!(0), json!(0.6), json!(1), json!({"tokenId":"smooth"})] {
        let look = json!({"width":40,"height":40,"radius":12,"cornerSmoothing":value});
        let mut image = look.clone();
        image["assetId"] = json!("image");
        for (kind, props) in [
            (NodeKind::Frame, look.clone()),
            (NodeKind::Group, look.clone()),
            (NodeKind::Rectangle, look),
            (NodeKind::Image, image),
        ] {
            if let Err(e) = commit(&[create("box", kind, props)]) {
                panic!("{value}: {:?} {}", e.field, e.message);
            }
        }
    }
}

#[test]
fn what_is_no_such_part_is_refused_by_name() {
    for value in [
        json!(-0.1),
        json!(1.01),
        json!(60),
        json!("ios"),
        json!([0.6]),
        json!(true),
    ] {
        let error = commit(&[merge("card", json!({"cornerSmoothing":value}))]);
        let error = error.err().unwrap_or_else(|| panic!("accepted: {value}"));
        assert_eq!(error.field.as_deref(), Some("cornerSmoothing"), "{value}");
        assert_eq!(
            error.message,
            "Expected a finite number within the supported range"
        );
    }
    let wrong_token = json!({"cornerSmoothing":{"tokenId":"wide"}});
    let error = commit(&[merge("card", wrong_token)]).err().unwrap();
    assert!(error.message.contains("Token type"), "{}", error.message);
}

#[test]
fn text_vectors_and_pages_have_no_corners_to_smooth() {
    let text = json!({"text":"a","styleId":"copy","cornerSmoothing":0.6});
    let vector = json!({"path":"M0 0h5","cornerSmoothing":0.6});
    for (kind, props) in [(NodeKind::Text, text), (NodeKind::Vector, vector)] {
        let name = kind.as_str().to_owned();
        let error = commit(&[create("other", kind, props)]).err().unwrap();
        assert_eq!(error.field.as_deref(), Some("props.cornerSmoothing"));
        let expected = format!(
            "Only a frame, group, rectangle or image has a box to paint ('cornerSmoothing' on {name} node)"
        );
        assert_eq!(error.message, expected);
        let state = json!({"text":"a","styleId":"copy","states":{"hover":{"cornerSmoothing":1}}});
        if name == "text" {
            let error = commit(&[create("other", NodeKind::Text, state)])
                .err()
                .unwrap();
            let field = Some("props.states.hover.cornerSmoothing");
            assert_eq!(error.field.as_deref(), field);
        }
    }
    let page = commit(&[merge("home", json!({"cornerSmoothing":0.6}))]);
    assert!(page.is_err());
}

#[test]
fn other_names_for_it_are_understood() {
    for name in [
        "squircle",
        "cornerShape",
        "smoothCorners",
        "continuousCorners",
        "cornersmoothing",
    ] {
        let error = commit(&[merge("card", json!({name:1}))]).err().unwrap();
        let suggestion = error
            .node
            .as_deref()
            .and_then(|node| node.suggestion.as_deref());
        assert_eq!(suggestion, Some("cornerSmoothing"), "{name}");
    }
}

#[test]
fn a_token_follows_the_theme_at_rest_and_in_a_state() {
    let token = json!({"tokenId":"smooth"});
    let props = json!({"cornerSmoothing":token,"states":{"hover":{"cornerSmoothing":token,"radius":8},
        "pressed":{"cornerSmoothing":0}}});
    let ops = [merge("card", props)];
    for (theme, expected) in [("default", json!(0.6)), ("night", json!(1))] {
        let props = resolved(&ops, theme, "card");
        assert_eq!(props["cornerSmoothing"], expected, "{theme}");
        assert_eq!(props["states"]["hover"]["cornerSmoothing"], expected);
        assert_eq!(props["states"]["pressed"]["cornerSmoothing"], json!(0));
    }
    let bad = json!({"states":{"hover":{"cornerSmoothing":2}}});
    let error = commit(&[merge("card", bad)]).err().unwrap();
    let field = Some("props.states.hover.cornerSmoothing");
    assert_eq!(error.field.as_deref(), field);
}

#[test]
fn an_instance_and_an_override_change_it() {
    let instance = |props: Value| {
        let mut all = json!({"componentId":"tile"});
        all.as_object_mut()
            .unwrap()
            .extend(props.as_object().unwrap().clone());
        [create("use", NodeKind::Instance, all)]
    };
    assert_eq!(
        resolved(&instance(json!({})), "default", "use/face")["cornerSmoothing"],
        0.6
    );
    let own = json!({"radius":20,"cornerSmoothing":{"tokenId":"smooth"},
        "overrides":{"face":{"cornerSmoothing":1}}});
    let ops = instance(own);
    assert_eq!(resolved(&ops, "default", "use")["cornerSmoothing"], 0.6);
    assert_eq!(resolved(&ops, "default", "use/face")["cornerSmoothing"], 1);
    assert_eq!(
        resolved(&ops, "default", "use/face")["radius"],
        16,
        "the rest stays"
    );
    let bad = instance(json!({"overrides":{"face":{"cornerSmoothing":2}}}));
    assert!(commit(&bad).is_err());
}

#[test]
fn a_merge_write_sets_and_removes_it() {
    let set = merge("card", json!({"cornerSmoothing":0.6}));
    let props = resolved(std::slice::from_ref(&set), "default", "card");
    assert_eq!(
        (&props["cornerSmoothing"], &props["radius"]),
        (&json!(0.6), &json!(24))
    );
    let unset = merge("card", json!({"cornerSmoothing":null}));
    let props = resolved(&[set, unset], "default", "card");
    assert!(props.get("cornerSmoothing").is_none());
    assert_eq!(props["radius"], 24);
}
