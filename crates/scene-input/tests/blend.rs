//! `blendMode`, lists of fills and the options of shadows (Task 65, P4): what a commit accepts and
//! refuses, with the field of each mistake, and what tokens, themes, styles, states, instances and merge
//! writes make of it.
#[allow(dead_code)]
mod fixture_support;
use fagent_layout::BlendMode;
use fagent_scene_input::{validate::Candidate, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// A frame `screen` in the theme `night` with a node of every kind, and a component `card` with a box
/// `tint`.
fn project() -> Snapshot {
    let mut snapshot = fixture(0, 0);
    let add = |value: Value| serde_json::from_value(value).unwrap();
    snapshot.tokens.extend([
        add(json!({"id":"ink","name":"Ink","type":"color",
            "value":{"default":"#111111","themes":{"night":"#eeeeee"}}})),
        add(json!({"id":"half","name":"Half","type":"number",
            "value":{"default":0.5,"themes":{"night":0.25}}})),
    ]);
    let box_of = |more: Value| {
        let mut props = json!({"width":100,"height":80});
        let more = more.as_object().unwrap().clone();
        props.as_object_mut().unwrap().extend(more);
        props
    };
    let tint = json!({"fill":["#ffffff","#00ff0033"],"blendMode":"multiply"});
    let master = json!({"component":{"name":"Card"},"blendMode":"screen"});
    let icon = json!({"component":{"name":"Icon"},"path":"M4 12h16"});
    snapshot.nodes.extend([
        node("card", NodeKind::Frame, Some("library"), box_of(master)),
        node("tint", NodeKind::Rectangle, Some("card"), box_of(tint)),
        node("icons", NodeKind::Frame, Some("library"), box_of(json!({}))),
        node("icon", NodeKind::Vector, Some("icons"), icon),
        node("home", NodeKind::Page, None, json!({})),
        node(
            "screen",
            NodeKind::Frame,
            Some("home"),
            json!({"width":390,"height":800,"theme":"night"}),
        ),
    ]);
    let copy = json!({"text":"Go","styleId":"copy"});
    for (id, kind, props) in [
        ("frame", NodeKind::Frame, box_of(json!({}))),
        ("group", NodeKind::Group, box_of(json!({}))),
        ("box", NodeKind::Rectangle, box_of(json!({}))),
        ("photo", NodeKind::Image, json!({"assetId":"image"})),
        ("words", NodeKind::Text, copy),
        ("star", NodeKind::Vector, json!({"path":"M4 12h16"})),
        ("use", NodeKind::Instance, json!({"componentId":"card"})),
        ("sign", NodeKind::Instance, json!({"componentId":"icon"})),
    ] {
        snapshot.nodes.push(node(id, kind, Some("screen"), props));
    }
    snapshot
}

fn merge(id: &str, props: Value) -> Operation {
    Operation::UpdateNode {
        id: id.into(),
        props,
        merge: true,
    }
}

fn style(id: &str, value: Value) -> Operation {
    let style = json!({"id":id,"name":id,"kind":"fill","value":value});
    let op = json!({"op":"upsert_style","style":style});
    serde_json::from_value(op).unwrap()
}

/// Applies `ops` and validates the result in full, as a commit does.
fn commit(ops: &[Operation]) -> Result<Snapshot> {
    let before = project();
    let mut candidate = Candidate::from_snapshot(&before);
    for (index, op) in ops.iter().enumerate() {
        let applied = candidate.apply(op, &mut BTreeSet::new());
        applied.map_err(|e| e.at(index))?;
    }
    candidate.validate()?;
    Ok(Snapshot {
        nodes: candidate.nodes.into_values().collect(),
        styles: candidate.styles.into_values().collect(),
        ..before
    })
}

/// The properties of node `id` in the theme of its frame.
fn resolved(snapshot: &Snapshot, id: &str) -> Value {
    let nodes = resolved_expanded_nodes(snapshot, "default").unwrap();
    nodes.into_iter().find(|n| n.id == id).unwrap().props
}

/// Where the error of a commit is and what it says.
#[track_caller]
fn refused(ops: &[Operation]) -> (String, String) {
    let error = commit(ops).expect_err("it was accepted");
    (error.field.unwrap_or_default(), error.message)
}

const LAYERS: [&str; 8] = [
    "frame", "group", "box", "photo", "words", "star", "use", "sign",
];

#[test]
fn every_layer_takes_every_mode() {
    for id in LAYERS {
        for (mode, _) in BlendMode::ALL {
            let snapshot = commit(&[merge(id, json!({ "blendMode": mode }))]);
            let snapshot = snapshot.unwrap_or_else(|e| panic!("{id} {mode}: {}", e.message));
            assert_eq!(resolved(&snapshot, id)["blendMode"], mode, "{id}");
        }
    }
    // The document names the first and the last of those that CSS has.
    let spec = prop_spec("blendMode").unwrap();
    for (mode, _) in [BlendMode::ALL[0], BlendMode::ALL[15], BlendMode::ALL[16]] {
        assert!(spec.value.contains(&format!("`{mode}`")), "{mode}");
    }
}

#[test]
fn a_mode_of_figma_gets_the_name_it_has_here() {
    for (written, says) in [
        ("COLOR_BURN", "Did you mean 'color-burn'?"),
        ("Soft light", "Did you mean 'soft-light'?"),
        ("hardLight", "Did you mean 'hard-light'?"),
        ("LINEAR_DODGE", "Did you mean 'plus-lighter'?"),
        ("Plus lighter", "Did you mean 'plus-lighter'?"),
        ("PLUS_DARKER", "'color-burn' comes close"),
        ("plus-darker", "'color-burn' comes close"),
        ("LINEAR_BURN", "'color-burn' comes close"),
        ("PASS_THROUGH", "Leave it out"),
        ("glow", "luminosity, plus-lighter"),
    ] {
        let (field, message) = refused(&[merge("box", json!({ "blendMode": written }))]);
        assert_eq!(field, "blendMode", "{written}");
        assert!(message.contains(says), "{written}: {message}");
        assert!(message.contains("one of normal, multiply"), "{message}");
    }
    let (field, _) = refused(&[merge("box", json!({"blendMode":["multiply"]}))]);
    assert_eq!(field, "blendMode");
    let (field, _) = refused(&[merge("home", json!({"blendMode":"multiply"}))]);
    assert_eq!(field, "props.blendMode", "not on a page");
    let error = commit(&[merge("box", json!({"mixBlendMode":"multiply"}))]);
    let suggestion = error.err().unwrap().node.unwrap().suggestion;
    assert_eq!(suggestion.as_deref(), Some("blendMode"));
}

fn fade() -> Value {
    json!([[0, {"tokenId":"ink"}], [1, "#ffffff00"]])
}

#[test]
fn a_list_of_fills_takes_every_paint_with_an_opacity_and_a_mode() {
    let list = json!([
        "#fff",
        {"tokenId":"ink"},
        {"styleId":"sky"},
        {"type":"solid","color":{"tokenId":"ink"},"opacity":{"tokenId":"half"},"blendMode":"overlay"},
        {"type":"linear","stops":fade(),"blendMode":"multiply"},
        {"type":"image","assetId":"image","fit":"cover","opacity":0.4,"blendMode":"plus-lighter"},
    ]);
    let night = json!([[0, "#eeeeee"], [1, "#ffffff00"]]);
    let sky = json!({"type":"conic","stops":night});
    let literal = json!([
        "#fff",
        "#eeeeee",
        sky,
        {"type":"solid","color":"#eeeeee","opacity":0.25,"blendMode":"overlay"},
        {"type":"linear","stops":night,"blendMode":"multiply"},
        {"type":"image","assetId":"image","fit":"cover","opacity":0.4,"blendMode":"plus-lighter"},
    ]);
    let sky = style("sky", json!({"type":"conic","stops":fade()}));
    for id in ["frame", "group", "box", "photo", "star", "use", "sign"] {
        let ops = [sky.clone(), merge(id, json!({ "fill": list }))];
        let snapshot = commit(&ops).unwrap_or_else(|e| panic!("{id}: {}", e.message));
        assert_eq!(resolved(&snapshot, id)["fill"], literal, "{id}");
        let authored = snapshot.nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(authored.props["fill"], list, "{id}: kept as written");
        for list in [json!([]), json!(vec!["#fff"; 8])] {
            assert!(
                commit(&[merge(id, json!({ "fill": list }))]).is_ok(),
                "{id}"
            );
        }
    }
    // One paint has an opacity as well, that of a text too.
    let half = json!({"type":"solid","color":"#336699","opacity":0.5});
    for id in LAYERS {
        assert!(
            commit(&[merge(id, json!({ "fill": half }))]).is_ok(),
            "{id}"
        );
    }
}

#[test]
fn a_mistake_in_a_list_names_its_entry() {
    let fill = |fill: Value| refused(&[merge("box", json!({ "fill": fill }))]);
    for (list, field, says) in [
        (json!(vec!["#fff"; 9]), "fill", "up to 8 fills"),
        (json!(["#fff", "red"]), "fill[1]", "#RRGGBB"),
        (json!(["#fff", 7]), "fill[1]", "hex color"),
        (json!(["#fff", ["#000"]]), "fill[1]", "hex color"),
        (json!([{"type":"glow"}]), "fill[0].type", "solid, linear"),
        (json!([{"type":"solid"}]), "fill[0].color", "needs a color"),
        (
            json!([{"type":"solid","color":"#fff","opacity":2}]),
            "fill[0].opacity",
            "range",
        ),
        (
            json!([{"type":"solid","color":"#fff","alpha":1}]),
            "fill[0].alpha",
            "a solid paint, which takes color, opacity",
        ),
        (
            json!(["#fff", {"type":"solid","color":"#fff","blendMode":"LINEAR_BURN"}]),
            "fill[1].blendMode",
            "color-burn",
        ),
        (
            json!(["#fff", {"type":"linear","stops":[[0,"#fff"]]}]),
            "fill[1].stops",
            "2 to 16",
        ),
        (
            json!([{"type":"solid","color":{"tokenId":"half"}}]),
            "fill[0].color",
            "type",
        ),
        // Alone it would have nothing in its box to blend with.
        (
            json!({"type":"solid","color":"#fff","blendMode":"multiply"}),
            "fill.blendMode",
            "own blendMode",
        ),
    ] {
        let (at, message) = fill(list.clone());
        assert_eq!(at, field, "{list}: {message}");
        assert!(message.contains(says), "{list}: {message}");
    }
    let (field, message) = refused(&[merge("words", json!({"fill":["#fff","#000"]}))]);
    assert_eq!(field, "fill");
    assert!(message.contains("needs a box"), "{message}");
    // Keyframes animate one color, which another fill may hide.
    let animations =
        json!([{"name":"a","duration":100,"keyframes":[{"fill":"#fff"},{"fill":"#000"}]}]);
    let (field, message) = refused(&[merge(
        "box",
        json!({"fill":["#fff","#0003"],"animations":animations}),
    )]);
    assert_eq!(field, "props.animations[0].keyframes[0].fill");
    assert!(message.contains("a list"), "{message}");
}

#[test]
fn a_fill_style_may_be_a_list_and_is_then_the_whole_fill() {
    let list = json!([{"tokenId":"ink"}, {"type":"solid","color":"#f00","blendMode":"hue"}]);
    let night = json!(["#eeeeee", {"type":"solid","color":"#f00","blendMode":"hue"}]);
    let both = || style("both", list.clone());
    for props in [
        json!({"fill":{"styleId":"both"}}),
        json!({"styleId":"both"}),
    ] {
        for id in ["box", "star"] {
            let snapshot = commit(&[both(), merge(id, props.clone())]).unwrap();
            assert_eq!(resolved(&snapshot, id)["fill"], night, "{id} {props}");
        }
    }
    let state = json!({"states":{"hover":{"fill":{"styleId":"both"}}}});
    let snapshot = commit(&[both(), merge("box", state)]).unwrap();
    assert_eq!(resolved(&snapshot, "box")["states"]["hover"]["fill"], night);

    for (ops, field, says) in [
        (
            vec![
                both(),
                merge("box", json!({"fill":["#fff",{"styleId":"both"}]})),
            ],
            "fill[1]",
            "only a whole fill",
        ),
        (
            vec![both(), merge("words", json!({"fill":{"styleId":"both"}}))],
            "fill",
            "needs a box",
        ),
        (
            vec![
                both(),
                merge("box", json!({"stroke":{"color":{"styleId":"both"}}})),
            ],
            "stroke.color",
            "only a whole fill",
        ),
        (
            vec![
                both(),
                merge("box", json!({"shadow":[{"color":{"styleId":"both"}}]})),
            ],
            "shadow[0].color",
            "a list of fills",
        ),
        // A style that names another could come back to itself.
        (
            vec![both(), style("more", json!([{"styleId":"both"}]))],
            "style.value",
            "no other styles",
        ),
        (
            vec![style(
                "more",
                json!(["#fff", {"type":"solid","color":"red"}]),
            )],
            "fill[1].color",
            "needs a color",
        ),
    ] {
        let (at, message) = refused(&ops);
        assert_eq!(at, field, "{message}");
        assert!(message.contains(says), "{message}");
    }
    // One color with an opacity is a color, for whatever takes only that.
    let faint = style(
        "faint",
        json!({"type":"solid","color":{"tokenId":"ink"},"opacity":0.5}),
    );
    let shadow = json!({"shadow":[{"color":{"styleId":"faint"}}]});
    let snapshot = commit(&[faint, merge("box", shadow)]).unwrap();
    assert_eq!(
        resolved(&snapshot, "box")["shadow"][0]["color"],
        "#eeeeee80"
    );
}

#[test]
fn shadows_have_a_mode_and_show_behind_the_box() {
    let shadow = |more: Value| {
        let mut layer = json!({"y":4,"blur":8,"color":{"tokenId":"ink"}});
        layer
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        merge("box", json!({"shadow":[layer]}))
    };
    for more in [
        json!({"blendMode":"multiply"}),
        json!({"showBehind":true}),
        json!({"showBehind":true,"blendMode":"color-dodge","inset":false}),
        json!({"showBehind":false,"blendMode":"screen","inset":true}),
    ] {
        let snapshot = commit(&[shadow(more.clone())]).unwrap();
        let layer = &resolved(&snapshot, "box")["shadow"][0];
        for (key, value) in more.as_object().unwrap() {
            assert_eq!(layer[key], *value, "{more}");
        }
    }
    for (more, field, says) in [
        (
            json!({"blendMode":"Multiply it"}),
            "blendMode",
            "one of normal",
        ),
        (json!({"showBehind":1}), "showBehind", "true or false"),
        (
            json!({"showBehind":true,"inset":true}),
            "showBehind",
            "outer",
        ),
        (
            json!({"opacity":1}),
            "opacity",
            "inset, blendMode and showBehind",
        ),
    ] {
        let (at, message) = refused(&[shadow(more.clone())]);
        assert_eq!(at, format!("shadow[0].{field}"), "{message}");
        assert!(message.contains(says), "{message}");
    }
}

/// What is no value of a property at rest is none in a state either.
#[test]
fn a_state_takes_no_object_without_a_type() {
    let odd = [
        ("fill", json!({"color":"#ffffff"})),
        ("fill", json!({"stops":[[0,"#fff"],[1,"#000"]]})),
        ("fill", json!({})),
        ("effects", json!({"radius":4})),
        ("effects", json!({})),
        ("blendMode", json!({})),
        ("blendMode", json!({"tokenId":"ink"})),
        ("opacity", json!({"value":0.5})),
        ("radius", json!({"topLeft":4})),
        ("stroke", json!({"width":4,"paint":"#fff"})),
        ("shadow", json!({"color":"#fff"})),
    ];
    for (key, value) in odd {
        for id in LAYERS {
            let hover = json!({"states":{"hover":{key:value}}});
            let at = commit(&[merge(id, hover)]);
            assert!(at.is_err(), "{id} {key} {value}");
        }
        let hover = json!({"states":{"hover":{key:value}}});
        let own = merge("use", json!({"overrides":{"tint":hover}}));
        assert!(commit(&[own]).is_err(), "override of {key} {value}");
    }
    let hover = || json!({"states":{"hover":{"fill":{"color":"#ffffff"}}}});
    let (at, message) = refused(&[merge("box", hover())]);
    assert_eq!(at, "props.states.hover.fill.type");
    assert!(
        message.starts_with("Paint type must be one of"),
        "{message}"
    );
    let (at, _) = refused(&[merge("use", json!({"overrides":{"tint":hover()}}))]);
    assert_eq!(at, "props.overrides.tint.states.hover.fill.type");
}

/// Older commits took such a `fill`. The project still opens, is imported and is written to elsewhere.
#[test]
fn a_stored_state_with_an_odd_fill_shows_the_resting_one() {
    let mut before = project();
    let hover = json!({"hover":{"fill":{"color":"#ffffff"}}});
    for (id, key, value) in [
        ("box", "states", hover.clone()),
        ("use", "overrides", json!({"tint":{"states":hover}})),
    ] {
        let node = before.nodes.iter_mut().find(|n| n.id == id).unwrap();
        node.props[key] = value;
    }
    let mut candidate = Candidate::from_snapshot(&before);
    candidate.validate().unwrap();
    assert_eq!(resolved(&before, "box")["states"], hover);
    assert_eq!(resolved(&before, "use/tint")["states"], hover);
    let write = merge("frame", json!({"opacity":0.5}));
    candidate.apply(&write, &mut BTreeSet::new()).unwrap();
    candidate.validate().unwrap();
}

#[test]
fn states_overrides_and_merge_writes_replace_the_value() {
    let list = || json!(["#ffffff", {"type":"solid","color":"#0000ff","blendMode":"screen"}]);
    let look = || json!({"fill":list(),"blendMode":"darken"});
    for id in ["frame", "box", "photo", "star", "use", "sign"] {
        let snapshot = commit(&[merge(id, json!({"states":{"hover":look()}}))]).unwrap();
        assert_eq!(resolved(&snapshot, id)["states"]["hover"], look(), "{id}");
    }
    let text = json!({"states":{"pressed":{"blendMode":"difference"}}});
    assert!(commit(&[merge("words", text)]).is_ok());
    for (id, state, field) in [
        ("box", json!({"blendMode":"blur"}), "blendMode"),
        ("box", json!({"fill":["#fff","x"]}), "fill[1]"),
        ("words", json!({"fill":["#fff"]}), "fill"),
        (
            "box",
            json!({"shadow":[{"color":"#000","blendMode":"no"}]}),
            "shadow[0].blendMode",
        ),
    ] {
        let (at, _) = refused(&[merge(id, json!({"states":{"hover":state}}))]);
        assert_eq!(at, format!("props.states.hover.{field}"));
    }

    // An instance is put there as its master says, or as it says itself.
    let plain = project();
    assert_eq!(resolved(&plain, "use")["blendMode"], "screen");
    assert_eq!(resolved(&plain, "use/tint")["blendMode"], "multiply");
    let own = merge(
        "use",
        json!({"blendMode":"normal","overrides":{"tint":look()}}),
    );
    let snapshot = commit(&[own]).unwrap();
    assert_eq!(resolved(&snapshot, "use")["blendMode"], "normal");
    let tint = resolved(&snapshot, "use/tint");
    assert_eq!(
        (&tint["fill"], &tint["blendMode"]),
        (&list(), &json!("darken"))
    );

    // A list is a value: it is never merged with the one before.
    let ops = [
        merge("box", json!({"fill":["#111","#222","#333"]})),
        merge("box", json!({"fill":list()})),
    ];
    assert_eq!(resolved(&commit(&ops).unwrap(), "box")["fill"], list());
}

/// The computed scene of `screen` in `snapshot`.
fn scene(snapshot: &Snapshot, frame: &str) -> Value {
    let options = SceneOptions {
        frame_id: frame.into(),
        width: 390.0,
        height: 800.0,
        theme: "default".into(),
        state: "default".into(),
    };
    let input = make_input(snapshot, &options).unwrap();
    let input: fagent_layout::LayoutInput = serde_json::from_value(input).unwrap();
    let step = fagent_layout::compute(&input, &Default::default()).unwrap();
    let fagent_layout::LayoutStep::Ready { scene } = step else {
        panic!("nothing to measure");
    };
    serde_json::to_value(scene).unwrap()
}

/// Designs without any of it keep their scene bytes and cache keys, and those where it says nothing as
/// well.
#[test]
fn a_scene_has_it_only_where_it_shows() {
    let find = |scene: &Value, id: &str| {
        let nodes = scene["nodes"].as_array().unwrap();
        nodes.iter().find(|n| n["id"] == id).unwrap().clone()
    };
    let with = |ops: &[Operation]| {
        let mut snapshot = commit(ops).unwrap();
        // Nothing here to measure texts with.
        snapshot.nodes.retain(|n| n.id != "words");
        snapshot
    };
    let plain = scene(
        &with(&[merge("use", json!({"blendMode":"normal"}))]),
        "screen",
    );
    let text = plain.to_string();
    // The box in the component has them.
    assert_eq!(text.matches("blendMode").count(), 1);
    assert_eq!(text.matches("showBehind").count(), 0);
    let nothing = json!({"blendMode":"normal"});
    let ops = ["use", "box", "star", "frame"].map(|id| merge(id, nothing.clone()));
    let same = scene(&with(&ops), "screen");
    assert_eq!(same["nodes"], plain["nodes"]);

    let look = json!({"blendMode":"hard-light","fill":[
        {"type":"solid","color":"#336699","opacity":0.5},
        {"type":"solid","color":"#ff0000","blendMode":"multiply"}],
        "shadow":[{"color":"#000","blendMode":"normal","showBehind":false},
            {"color":"#000","blendMode":"darken","showBehind":true}]});
    let shown = scene(&with(&[merge("box", look)]), "screen");
    let shown = find(&shown, "box");
    assert_eq!(shown["blendMode"], "hard-light");
    assert_eq!(shown["fill"], "#33669980");
    let red = json!([{"type":"solid","color":"#ff0000","blendMode":"multiply"}]);
    assert_eq!(shown["extraFills"], red);
    let shadow = |i: usize| shown["shadow"][i].as_object().unwrap();
    assert!(!shadow(0).contains_key("blendMode") && !shadow(0).contains_key("showBehind"));
    assert_eq!(
        (&shadow(1)["blendMode"], &shadow(1)["showBehind"]),
        (&json!("darken"), &json!(true))
    );

    // A frame drawn by itself has nothing behind it, the master of a component too.
    let ops = [merge("frame", json!({"blendMode":"multiply"}))];
    let nested = with(&ops);
    assert_eq!(
        find(&scene(&nested, "screen"), "frame")["blendMode"],
        "multiply"
    );
    for root in ["frame", "card"] {
        assert!(
            find(&scene(&nested, root), root).get("blendMode").is_none(),
            "{root}"
        );
    }
}

/// Shadows of glyphs are never cut under them, and take a mode like those of a box.
#[test]
fn a_shadow_of_a_text_takes_a_mode_and_is_always_behind() {
    let shadow = |more: Value| {
        let mut layer = json!({"y":2,"color":"#000"});
        let more = more.as_object().unwrap().clone();
        layer.as_object_mut().unwrap().extend(more);
        [merge("words", json!({"shadow":[layer]}))]
    };
    let snapshot = commit(&shadow(json!({"blendMode":"multiply"}))).unwrap();
    assert_eq!(
        resolved(&snapshot, "words")["shadow"][0]["blendMode"],
        "multiply"
    );
    assert!(commit(&shadow(json!({"showBehind":false}))).is_ok());
    let (field, message) = refused(&shadow(json!({"showBehind":true})));
    assert_eq!(field, "shadow[0].showBehind");
    assert!(
        message.contains("always there behind the glyphs"),
        "{message}"
    );
}

/// A style that is one color names no other, so that none can lead back to itself; not even one that is
/// stored like that.
#[test]
fn a_style_does_not_need_itself() {
    let solid = |color: Value| json!({"type":"solid","color":color,"opacity":0.5});
    let named = |id: &str| json!({ "styleId": id });
    let first = style("one", json!("#ffffff"));
    for id in ["one", "two"] {
        let (at, message) = refused(&[first.clone(), style(id, solid(named("one")))]);
        assert_eq!(at, "style.value");
        assert!(message.starts_with("Style aliases"), "{message}");
    }
    let speckled = json!({"type":"noise","colors":[named("one")]});
    commit(&[first.clone(), style("two", speckled)]).unwrap();

    let mut stored = project();
    for (id, other) in [("one", "two"), ("two", "one"), ("self", "self")] {
        let style = json!({"id":id,"name":id,"kind":"fill","value":solid(named(other))});
        stored.styles.push(serde_json::from_value(style).unwrap());
    }
    for fill in [
        named("one"),
        solid(named("self")),
        json!({"type":"noise","colors":[named("two")]}),
    ] {
        let mut candidate = Candidate::from_snapshot(&stored);
        let write = merge("box", json!({ "fill": fill }));
        assert!(candidate.apply(&write, &mut BTreeSet::new()).is_err());
    }
}
