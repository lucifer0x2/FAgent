//! Vectors (Task 61): what a commit accepts and refuses, with the field and the message of each
//! mistake, and what resolution makes of tokens, themes and states.
mod fixture_support;
use fagent_scene_input::{validate::Candidate, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

const SEARCH: &str = "m21 21-4-4M3 11a8 8 0 1 0 16 0 8 8 0 1 0-16 0";

/// A frame `bar` on page `home`, tokens of each type, a solid and a gradient fill style.
fn project() -> Snapshot {
    let mut snapshot = fixture(0, 0);
    let token = |id: &str, kind: &str, value: Value| {
        serde_json::from_value(json!({"id":id,"name":id,"type":kind,"value":value})).unwrap()
    };
    snapshot.tokens.extend([
        token(
            "ink",
            "color",
            json!({"default":"#111827","themes":{"night":"#EEF2FF"}}),
        ),
        token("thin", "dimension", json!(1.5)),
        token("half", "number", json!(0.5)),
    ]);
    let style = |id: &str, value: Value| {
        serde_json::from_value(json!({"id":id,"name":id,"kind":"fill","value":value})).unwrap()
    };
    snapshot.styles.extend([
        style("accent", json!({"tokenId":"ink"})),
        style("fade", gradient()),
    ]);
    snapshot.nodes.extend([
        node("home", NodeKind::Page, None, json!({})),
        node(
            "bar",
            NodeKind::Frame,
            Some("home"),
            json!({"width":390,"height":56}),
        ),
    ]);
    snapshot
}

fn gradient() -> Value {
    json!({"type":"linear","stops":[[0,"#ffffff"],[1,{"tokenId":"ink"}]]})
}

fn create(parent: &str, props: Value) -> Operation {
    Operation::CreateNode {
        id: "icon".into(),
        kind: NodeKind::Vector,
        parent_id: Some(parent.into()),
        props,
        index: None,
    }
}

/// Applies `ops` and validates the result in full, as a commit does.
fn commit(ops: &[Operation]) -> Result<Candidate> {
    let mut candidate = Candidate::from_snapshot(&project());
    let mut changed = BTreeSet::new();
    for (index, op) in ops.iter().enumerate() {
        candidate.apply(op, &mut changed).map_err(|e| e.at(index))?;
    }
    candidate.validate()?;
    Ok(candidate)
}

fn refused(props: Value) -> StorageError {
    let error = commit(&[create("bar", props.clone())]);
    let Err(error) = error else {
        panic!("accepted: {props}");
    };
    assert_eq!(error.code, "VALIDATION_FAILED", "{props}");
    assert_eq!(error.op_index, Some(0), "{props}");
    let node = error.node.as_deref().expect("the error names its node");
    assert_eq!(node.node_id.as_deref(), Some("icon"), "{props}");
    error
}

/// Fails unless the vector with `props` is refused at `field` with `message`.
fn check(props: Value, field: &str, message: &str) {
    let error = refused(props.clone());
    assert_eq!(
        error.field.as_deref(),
        Some(field),
        "{props}: {}",
        error.message
    );
    assert_eq!(error.message, message, "{props}");
}

#[test]
fn every_property_of_a_vector_is_accepted() {
    let parts = json!([
        {"d":"M3 11a8 8 0 1 0 16 0","fill":"none"},
        {"d":"m21 21-4-4","fill":{"tokenId":"ink"},"stroke":"none","fillRule":"evenodd","opacity":0.5},
        {"d":"M0 0h24","fill":{"styleId":"accent"},"stroke":{"width":3},"opacity":{"tokenId":"half"}},
        {"d":"M0 0v24","stroke":{"color":{"tokenId":"ink"},"dash":[]}},
    ]);
    for props in [
        json!({"path":SEARCH}),
        json!({"path":SEARCH,"stroke":{"color":{"tokenId":"ink"},"width":2}}),
        json!({"path":parts,"fill":gradient(),"stroke":{"color":"#000","width":{"tokenId":"thin"},
            "cap":"butt","join":"bevel","dash":[4,2]},"viewBox":[0,-960,960,960],"fillRule":"nonzero"}),
        json!({"path":SEARCH,"fill":"none","stroke":{"color":{"styleId":"accent"},"cap":"square",
            "join":"miter","dash":null}}),
        json!({"path":SEARCH,"styleId":"fade","viewBox":[120,24.5],"width":"hug","height":20}),
        json!({"path":SEARCH,"name":"Search","visible":false,"x":4,"y":{"tokenId":"half"},
            "minWidth":8,"maxHeight":40,"opacity":0.5,"width":"50%",
            "responsive":[{"maxWidth":600,"props":{"width":16}}],
            "links":[{"to":"bar"}],"exportSettings":[{"format":"svg"}],
            "animations":[{"name":"spin","duration":300,"keyframes":[{"offset":0,"rotate":0,
                "fill":"#000000"},{"offset":1,"rotate":360,"fill":"#ffffff"}]}],
            "states":{"hover":{"fill":gradient(),"opacity":1,"stroke":{"color":"#ff0000"}},
                "pressed":{"fill":"none"}}}),
    ] {
        if let Err(e) = commit(&[create("bar", props.clone())]) {
            panic!("{props}: {:?} {}", e.field, e.message);
        }
    }
}

#[test]
fn path_data_is_refused_with_the_place_of_the_mistake() {
    let start = "Path data must start with M or m";
    check(
        json!({"path":"M0 0L5 5#junk"}),
        "props.path",
        "Path data is invalid at character 9 ('#'): expected a number or a command (M L H V C S Q T A Z)",
    );
    check(json!({"path":""}), "props.path", start);
    check(json!({"path":"L5 5"}), "props.path", start);
    check(
        json!({"path":[{"d":"M0 0h5"},{"d":"M0 0"},{"d":"5 5"}]}),
        "props.path[2].d",
        start,
    );
    let long = format!("M0 0{}", "h1".repeat((20_480 - 4) / 2));
    check(
        json!({"path":long}),
        "props.path",
        "Path data has 20480 bytes; a vector takes 16384. Simplify it, or import the picture as a PNG",
    );
    // The limit is one of all entries together.
    let half = format!("M0 0{}", "h1".repeat(5_000));
    let error = refused(json!({"path":[{"d":half},{"d":half}]}));
    assert_eq!(error.field.as_deref(), Some("props.path"));
    assert!(
        error.message.starts_with("Path data has 20008 bytes;"),
        "{}",
        error.message
    );
    for (parts, count) in [(json!([]), 0), (json!(vec![json!({"d":"M0 0"}); 65]), 65)] {
        check(
            json!({ "path": parts }),
            "props.path",
            &format!("path takes 1 to 64 entries, this has {count}"),
        );
    }
    let required = "A vector requires path. Tree reads leave it out: copy the node with \
                    duplicate_subtree, or read it with properties:[\"path\"]";
    check(json!({"fill":"#000"}), "props.path", required);
    let unset = Operation::UpdateNode {
        id: "icon".into(),
        props: json!({"path":null}),
        merge: true,
    };
    let error = commit(&[create("bar", json!({"path":SEARCH})), unset]);
    let error = error.err().unwrap();
    assert_eq!(
        (error.op_index, error.message.as_str()),
        (Some(1), required)
    );
}

/// Layout reads an entry by position too; a commit takes entries by name only.
#[test]
fn an_entry_is_an_object_with_known_keys() {
    let shape = "An entry of path is an object {d, fill?, stroke?, fillRule?, opacity?, op?}";
    for entry in [json!(["M0 0h5", "evenodd"]), json!("M0 0h5"), json!(null)] {
        check(
            json!({"path":[{"d":"M0 0"}, entry]}),
            "props.path[1]",
            shape,
        );
    }
    check(
        json!({"path":[{"fill":"#000"}]}),
        "props.path[0].d",
        "An entry of path requires d, its SVG path data",
    );
    check(
        json!({"path":[{"d":"M0 0","transform":"scale(2)"}]}),
        "props.path[0].transform",
        "Unsupported key 'transform'; an entry of path takes d, fill, stroke, fillRule, opacity and op",
    );
    check(
        json!({"path":{"d":"M0 0"}}),
        "props.path",
        "path takes SVG path data, or a list of 1 to 64 {d, fill?, stroke?, fillRule?, opacity?, op?}, bottom first",
    );
    // A path in the place of a key is not repeated as a whole.
    let long = format!("M0 0{}", "h1".repeat(400));
    let error = refused(json!({"path":[{(long.as_str()):"d"}]}));
    assert!(error.message.len() < 160 && error.field.unwrap().len() < 80);
}

#[test]
fn the_paint_of_an_entry_names_its_place() {
    let at = |key: &str, value: Value| {
        let mut entry = json!({"d":"M0 0h5"});
        entry[key] = value;
        json!({"path":[{"d":"M0 0"},{"d":"M0 0"},entry],"stroke":{"color":"#000"}})
    };
    let solid = "The fill of an entry must be #RGB, #RGBA, #RRGGBB or #RRGGBBAA, a color token, a solid fill style or \"none\"";
    check(at("fill", json!("red")), "props.path[2].fill", solid);
    check(
        at("fill", gradient()),
        "props.path[2].fill",
        "The fill of an entry is solid; put a gradient on the vector's own fill",
    );
    let color = "Stroke color must be one #RGB, #RGBA, #RRGGBB or #RRGGBBAA, a color token or a solid fill style";
    check(
        at("stroke", json!({"color":"red"})),
        "props.path[2].stroke.color",
        color,
    );
    check(
        at("stroke", json!({"color":{"tokenId":"thin"}})),
        "props.path[2].stroke.color",
        "Token type does not match this property",
    );
    check(
        at("fill", json!({"styleId":"fade"})),
        "props.path[2].fill",
        "Color must be a solid color; the fill style is a gradient",
    );
    check(
        at("fillRule", json!("odd")),
        "props.path[2].fillRule",
        "fillRule must be nonzero or evenodd",
    );
    check(
        at("opacity", json!(2)),
        "props.path[2].opacity",
        "Expected a finite number within the supported range",
    );
    // Without a color of its own or of the vector it would not be drawn.
    check(
        json!({"path":[{"d":"M0 0h5","stroke":{"width":2}}]}),
        "props.path[0].stroke.color",
        "Stroke requires color",
    );
}

#[test]
fn a_vector_takes_one_centered_stroke() {
    let with = |stroke: Value| json!({"path":SEARCH,"stroke":stroke});
    check(
        with(json!({"color":"#000","align":"inside"})),
        "props.stroke.align",
        "A vector's stroke is centered on its path; use color, width, cap, join and dash",
    );
    let shape =
        "A vector takes one stroke {color, width?, cap?, join?, miterLimit?, dash?, dashOffset?, taper?}";
    check(
        with(json!([{"color":"#000"}])),
        "props.stroke",
        &format!("{shape}, not a list"),
    );
    check(with(json!("none")), "props.stroke", shape);
    check(
        with(json!({"width":2})),
        "props.stroke.color",
        "Stroke requires color",
    );
    check(
        with(json!({"color":["#000","#fff"]})),
        "props.stroke.color",
        "Stroke color must be one #RGB, #RGBA, #RRGGBB or #RRGGBBAA, a color token or a solid fill style",
    );
    check(
        with(json!({"color":"#000","width":[1,2]})),
        "props.stroke.width",
        "Stroke width must be one number 0..100000 in viewBox units, or a dimension token",
    );
    check(
        with(json!({"color":"#000","cap":"flat"})),
        "props.stroke.cap",
        "Stroke cap must be round, butt, square",
    );
    check(
        with(json!({"color":"#000","join":3})),
        "props.stroke.join",
        "Stroke join must be round, miter, bevel",
    );
    for dash in [
        json!([1]),
        json!([0, 1]),
        json!([1, 20_000]),
        json!("4 2"),
        json!([4, 2, 1]),
        json!([4, 2, "1", 2]),
        json!(vec![1; 10]),
    ] {
        check(
            with(json!({"color":"#000","dash":dash})),
            "props.stroke.dash",
            "Stroke dash must be [on, off] or up to 4 such pairs: lengths in viewBox units, each greater than 0 and at most 10000, or [] for solid",
        );
    }
    check(
        with(json!({"color":"#000","linecap":"round"})),
        "props.stroke.linecap",
        "Unsupported stroke key 'linecap'; a vector's stroke takes color, width, cap, join, miterLimit, dash, dashOffset and taper",
    );
    for limit in [json!(0.5), json!(101), json!("4")] {
        check(
            with(json!({"color":"#000","miterLimit":limit})),
            "props.stroke.miterLimit",
            "Stroke miterLimit must be a number 1..100: the longest miter in stroke widths",
        );
    }
    check(
        with(json!({"color":"#000","dashOffset":100_001})),
        "props.stroke.dashOffset",
        "Stroke dashOffset must be a number -100000..100000: how far into the dash the stroke begins, in viewBox units",
    );
    // `join` stays unknown on a box.
    let boxed = json!({"stroke":{"color":"#000","join":"round"}});
    let error = commit(&[update("bar", boxed)]);
    assert_eq!(error.err().unwrap().field.as_deref(), Some("stroke.join"));
}

#[test]
fn view_box_and_fill_rule_take_literals() {
    let rule = "viewBox takes [width, height] or [x, y, width, height]; width and height must be greater than 0";
    for bad in [
        json!([24]),
        json!([0, 24]),
        json!([0, 0, 24, -1]),
        json!([1, 2, 3, 4, 5]),
        json!("0 0 24 24"),
        json!([{"tokenId":"thin"}, 24]),
        json!([24, 100_001]),
    ] {
        check(json!({"path":SEARCH,"viewBox":bad}), "props.viewBox", rule);
    }
    check(
        json!({"path":SEARCH,"fillRule":true}),
        "props.fillRule",
        "fillRule must be nonzero or evenodd",
    );
}

#[test]
fn keys_of_boxes_and_text_are_refused_with_the_allowed_ones() {
    for (key, value) in [
        ("radius", json!(4)),
        ("clip", json!(true)),
        ("shadow", json!([])),
        ("layout", json!({"mode":"row"})),
        ("theme", json!("night")),
        ("text", json!("x")),
        ("assetId", json!("image")),
        ("slot", json!(true)),
        ("svg", json!("<svg/>")),
    ] {
        let mut props = json!({ "path": SEARCH });
        props[key] = value;
        let error = refused(props);
        assert_eq!(error.field.unwrap(), format!("props.{key}"));
        let node = error.node.unwrap();
        assert_eq!(node.node_kind.as_deref(), Some("vector"));
        let allowed = node.allowed_keys.unwrap();
        for own in ["path", "viewBox", "fill", "stroke", "states", "component"] {
            assert!(allowed.iter().any(|k| k == own), "{own}");
        }
        assert!(!allowed.iter().any(|k| k == key), "{key}");
        let near = (key == "svg").then_some("path");
        assert_eq!(node.suggestion.as_deref(), near, "{key}");
    }
    let boxed = allowed_props(&NodeKind::Rectangle);
    assert!(!boxed.contains(&"path") && boxed.contains(&"radius") && boxed.contains(&"shadow"));
}

#[test]
fn a_page_takes_no_vector() {
    let message = "A page shows only frames; put the vector in a frame, for example frame#icons";
    let error = commit(&[create("home", json!({"path":SEARCH}))]);
    let error = error.err().unwrap();
    assert_eq!(error.field.as_deref(), Some("parentId"));
    assert_eq!(error.message, message);
    assert_eq!(error.node.unwrap().node_id.as_deref(), Some("icon"));
    let moved = Operation::ReparentNode {
        id: "icon".into(),
        parent_id: "home".into(),
        index: None,
    };
    let error = commit(&[create("bar", json!({"path":SEARCH})), moved]);
    let error = error.err().unwrap();
    assert_eq!((error.op_index, error.message.as_str()), (Some(1), message));
}

/// AC 2: a token that only an entry names is a reference like any other.
#[test]
fn a_token_in_one_entry_is_checked_and_follows_the_theme() {
    let props =
        json!({"path":[{"d":"M0 0h9","fill":"#ff0000"},{"d":"M0 0v9","fill":{"tokenId":"ink"}}]});
    let before = commit(&[create("bar", props.clone())]).unwrap();
    let keys = validate::reference_keys(&props);
    assert_eq!(keys.into_iter().collect::<Vec<_>>(), ["token:ink"]);

    let color = |theme: &str| {
        let snapshot = Snapshot {
            nodes: before.nodes.values().cloned().collect(),
            ..project()
        };
        let options = SceneOptions {
            frame_id: "bar".into(),
            width: 390.,
            height: 56.,
            theme: theme.into(),
            state: "default".into(),
        };
        let input = make_input(&snapshot, &options).unwrap();
        input["nodes"][1]["props"]["path"][1]["fill"].clone()
    };
    assert_eq!(
        (color("default"), color("night")),
        (json!("#111827"), json!("#EEF2FF"))
    );

    // The same change on a box with the token as its fill fails alike.
    let changed = |props: Value, kind: NodeKind, value: Option<Value>| {
        let mut after = before.clone();
        after
            .nodes
            .insert("icon".into(), node("icon", kind, Some("bar"), props));
        match value {
            Some(value) => {
                let mut token = after.tokens["ink"].clone();
                (token.token_type, token.value) = ("dimension".into(), value);
                after.tokens.insert("ink".into(), token);
            }
            None => drop(after.tokens.remove("ink")),
        }
        after.styles.clear();
        after.nodes.retain(|_, n| n.kind != NodeKind::Text);
        after.validate().err().unwrap()
    };
    for value in [Some(json!(4)), None] {
        let vector = changed(props.clone(), NodeKind::Vector, value.clone());
        let fill = json!({"fill":{"tokenId":"ink"}});
        let boxed = changed(fill, NodeKind::Rectangle, value);
        assert_eq!(
            (&vector.code, &vector.message),
            (&boxed.code, &boxed.message)
        );
        assert_eq!(vector.field.as_deref(), Some("props.path[1].fill"));
    }
}

#[test]
fn a_state_patches_the_resting_stroke() {
    let props = json!({"path":SEARCH,"stroke":{"color":"#111111","width":{"tokenId":"thin"},"cap":"butt","dash":[2,2]},
        "states":{"hover":{"stroke":{"color":{"tokenId":"ink"}}},"focus":{"stroke":{"dash":[],"width":3}},
            "pressed":{"opacity":0.5}}});
    let candidate = commit(&[create("bar", props.clone())]).unwrap();
    let resolved = candidate.resolve_props(&candidate.nodes["icon"]).unwrap();
    assert_eq!(
        resolved["states"],
        json!({"hover":{"stroke":{"color":"#111827","width":1.5,"cap":"butt","dash":[2,2]}},
            "focus":{"stroke":{"color":"#111111","width":3,"cap":"butt","dash":[]}},
            "pressed":{"opacity":0.5}})
    );
    // What was written stays as it is.
    assert_eq!(candidate.nodes["icon"].props, props);
    // On a box a state replaces the stroke, as before.
    let mut boxed = candidate.nodes["bar"].clone();
    boxed.props =
        json!({"stroke":{"color":"#000","width":4},"states":{"hover":{"stroke":{"color":"#fff"}}}});
    let resolved = candidate.resolve_props(&boxed).unwrap();
    assert_eq!(
        resolved["states"]["hover"]["stroke"],
        json!({"color":"#fff"})
    );

    let state = |state: Value| json!({"path":SEARCH,"states":{"hover":state}});
    check(
        state(json!({"stroke":{"width":2}})),
        "props.states.hover.stroke.color",
        "Stroke requires color",
    );
    check(
        state(json!({"stroke":{"color":"#000","align":"center"}})),
        "props.states.hover.stroke.align",
        "A vector's stroke is centered on its path; use color, width, cap, join and dash",
    );
    let error = refused(state(json!({"radius":4})));
    assert_eq!(error.field.as_deref(), Some("props.states.hover.radius"));
    let allowed = error.node.unwrap().allowed_keys.unwrap();
    assert_eq!(allowed, ["fill", "opacity", "stroke"]);
    let error = refused(state(json!({"shadow":[]})));
    assert!(
        error.message.contains("wrap the vector in a frame"),
        "{}",
        error.message
    );
}

/// A vector inside a component frame is recolored by an override, like any descendant.
#[test]
fn an_instance_recolors_the_vector_in_its_master() {
    let icon = Operation::CreateNode {
        id: "lens".into(),
        kind: NodeKind::Vector,
        parent_id: Some("master".into()),
        props: json!({"path":SEARCH,"width":"fill","stroke":{"color":"#000000","width":2,"cap":"butt"},
            "states":{"hover":{"stroke":{"color":"#ff0000"}}}}),
        index: None,
    };
    let with = |patch: Value| Operation::CreateNode {
        id: "use".into(),
        kind: NodeKind::Instance,
        parent_id: Some("bar".into()),
        props: json!({"componentId":"master","overrides":{"lens":patch}}),
        index: None,
    };
    let patch = json!({"stroke":{"color":{"tokenId":"ink"},"width":3}});
    let candidate = commit(&[icon.clone(), with(patch)]).unwrap();
    let snapshot = Snapshot {
        nodes: candidate.nodes.values().cloned().collect(),
        ..project()
    };
    let nodes = resolved_expanded_nodes(&snapshot, "night").unwrap();
    let lens = nodes.iter().find(|n| n.id == "use/lens").unwrap();
    assert_eq!(lens.kind, NodeKind::Vector);
    let (ink, width) = (json!("#EEF2FF"), json!(3));
    assert_eq!(
        lens.props["stroke"],
        json!({"color":ink,"width":width,"cap":"butt"})
    );
    let hover = json!({"color":"#ff0000","width":width,"cap":"butt"});
    assert_eq!(lens.props["states"]["hover"]["stroke"], hover);
    for (patch, field) in [
        (json!({"radius":4}), "props.overrides.lens.radius"),
        (json!({"path":SEARCH}), "props.overrides.lens.path"),
        (
            json!({"stroke":{"align":"inside"}}),
            "props.overrides.lens.stroke.align",
        ),
    ] {
        let error = commit(&[icon.clone(), with(patch)]).err().unwrap();
        assert_eq!(error.field.as_deref(), Some(field), "{}", error.message);
    }
}
