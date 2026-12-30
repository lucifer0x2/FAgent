//! `fontFeatures`, `fontVariations` and `textDecoration` with a look of its own: their keys and
//! limits, the axes of the font, and what themes, styles, instances, states and merge writes make
//! of them.
mod fixture_support;
use fagent_scene_input::{validate::Candidate, *};
use fixture_support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn font(id: &str, weight: u16, axes: Value) -> Font {
    let mut font = json!({"id":id,"family":"Face","weight":weight,"style":"normal",
        "assetId":null,"contentHash":id,"status":"ready"});
    if !axes.is_null() {
        font["axes"] = axes;
    }
    serde_json::from_value(font).unwrap()
}

/// Frame `card` with the text `price` in the variable font `wide`, a master `row` with the text
/// `amount`, fonts without axes and with unknown ones, and tokens.
fn project() -> Snapshot {
    let mut snapshot = fixture(0, 0);
    let axis = |tag: &str, min: f32, max: f32| json!({"tag":tag,"min":min,"default":max,"max":max});
    let axes = json!([
        axis("wght", 100.0, 900.0),
        axis("wdth", 62.5, 100.0),
        axis("slnt", -10.0, 0.0)
    ]);
    snapshot.fonts.extend([
        font("wide", 400, axes),
        font("static", 700, json!([])),
        font("old", 300, Value::Null),
    ]);
    let token = |id: &str, kind: &str, value: Value| {
        serde_json::from_value(json!({"id":id,"name":id,"type":kind,"value":value})).unwrap()
    };
    snapshot.tokens.extend([
        token(
            "narrow",
            "number",
            json!({"default":85,"themes":{"night":62.5}}),
        ),
        token(
            "tabular",
            "number",
            json!({"default":1.0,"themes":{"night":0}}),
        ),
        token(
            "line",
            "dimension",
            json!({"default":2,"themes":{"night":3}}),
        ),
        token(
            "ink",
            "color",
            json!({"default":"#111111","themes":{"night":"#eeeeee"}}),
        ),
    ]);
    let text = json!({"text":"1,204","fontId":"wide","fontSize":16,"lineHeight":24});
    let frame =
        |id: &str, parent: &str, props: Value| node(id, NodeKind::Frame, Some(parent), props);
    snapshot.nodes.extend([
        node("home", NodeKind::Page, None, json!({})),
        frame("card", "home", json!({"width":390,"height":200})),
        node("price", NodeKind::Text, Some("card"), text.clone()),
        frame(
            "row",
            "library",
            json!({"component":{"name":"Row"},"width":200,"height":40}),
        ),
        node("amount", NodeKind::Text, Some("row"), {
            let mut text = text;
            text["fontFeatures"] = json!({"tnum":1});
            text["textDecoration"] = json!({"line":"underline","style":"dotted"});
            text
        }),
    ]);
    snapshot
}

/// Applies `ops` and validates the result in full, as a commit does.
fn commit(ops: &[Operation]) -> Result<Snapshot> {
    let before = project();
    let mut candidate = Candidate::from_snapshot(&before);
    for op in ops {
        candidate.apply(op, &mut BTreeSet::new())?;
    }
    candidate.validate()?;
    Ok(Snapshot {
        nodes: candidate.nodes.into_values().collect(),
        styles: candidate.styles.into_values().collect(),
        ..before
    })
}

/// A merge write.
fn merge(id: &str, props: Value) -> Operation {
    let mut write = update(id, props);
    if let Operation::UpdateNode { merge, .. } = &mut write {
        *merge = true;
    }
    write
}

fn price(props: Value) -> Result<Snapshot> {
    commit(&[merge("price", props)])
}

/// The code, field and message of the refusal of `props` on the text.
fn refused(props: Value) -> (String, String, String) {
    let error = price(props.clone()).err();
    let error = error.unwrap_or_else(|| panic!("accepted: {props}"));
    (error.code, error.field.unwrap_or_default(), error.message)
}

/// The props of node `id` after `ops`, as a scene is computed from them.
fn resolved(ops: &[Operation], theme: &str, id: &str) -> Value {
    let nodes = resolved_expanded_nodes(&commit(ops).unwrap(), theme).unwrap();
    let node = nodes.into_iter().find(|n| n.id == id);
    node.unwrap_or_else(|| panic!("no {id}")).props
}

fn instance(overrides: Value) -> Operation {
    Operation::CreateNode {
        id: "use".into(),
        kind: NodeKind::Instance,
        parent_id: Some("card".into()),
        props: json!({"componentId":"row","overrides":{"amount":overrides}}),
        index: None,
    }
}

#[test]
fn every_form_is_accepted_and_kept_as_written() {
    let sixteen: Value = (1..=16).map(|i| (format!("ss{i:02}"), json!(1))).collect();
    for (key, value) in [
        ("fontFeatures", json!({"tnum":1,"ss01":1,"liga":0})),
        ("fontFeatures", json!({"aalt":255,"c2sc":1})),
        ("fontFeatures", json!({})),
        ("fontFeatures", sixteen),
        ("fontVariations", json!({"wdth":85})),
        ("fontVariations", json!({"wdth":62.5,"slnt":-10})),
        ("fontVariations", json!({})),
        ("textDecoration", json!("line-through")),
        ("textDecoration", json!({"line":"underline"})),
        ("textDecoration", json!({"line":"none","color":"#fff"})),
        (
            "textDecoration",
            json!({"line":"line-through","style":"double","thickness":0.5}),
        ),
        (
            "textDecoration",
            json!({"line":"underline","style":"wavy","thickness":1000,"offset":-1000,"color":"#abcd","skipInk":true}),
        ),
    ] {
        let ops = [merge("price", json!({key:value}))];
        assert_eq!(resolved(&ops, "default", "price")[key], value);
    }
}

#[test]
fn an_error_names_the_tag_or_the_key() {
    let seventeen: Value = (1..=17).map(|i| (format!("ss{i:02}"), json!(1))).collect();
    let nine: Value = (1..=9).map(|i| (format!("AX{i:02}"), json!(1))).collect();
    for (key, value, field) in [
        ("fontFeatures", json!("tnum"), ""),
        ("fontFeatures", json!(["tnum"]), ""),
        ("fontFeatures", seventeen, ""),
        ("fontFeatures", json!({"tn":1}), ".tn"),
        ("fontFeatures", json!({"tabular":1}), ".tabular"),
        ("fontFeatures", json!({"tnüm":1}), ".tnüm"),
        ("fontFeatures", json!({"tnum":true}), ".tnum"),
        ("fontFeatures", json!({"tnum":0.5}), ".tnum"),
        ("fontFeatures", json!({"tnum":-1}), ".tnum"),
        ("fontFeatures", json!({"tnum":256}), ".tnum"),
        (
            "fontFeatures",
            json!({"tnum":{"tokenId":"narrow"},"liga":{"tokenId":"line"}}),
            ".liga",
        ),
        ("fontVariations", json!(85), ""),
        ("fontVariations", nine, ""),
        ("fontVariations", json!({"width":85}), ".width"),
        ("fontVariations", json!({"wdth":"85%"}), ".wdth"),
        ("fontVariations", json!({"wght":500}), ".wght"),
        ("fontVariations", json!({"ital":1}), ".ital"),
        ("fontVariations", json!({"opsz":12}), ".opsz"),
        ("textDecoration", json!("overline"), ""),
        ("textDecoration", json!(["underline"]), ""),
        ("textDecoration", json!({}), ".line"),
        ("textDecoration", json!({"line":"overline"}), ".line"),
        (
            "textDecoration",
            json!({"line":"underline","style":"curly"}),
            ".style",
        ),
        (
            "textDecoration",
            json!({"line":"underline","thickness":-1}),
            ".thickness",
        ),
        (
            "textDecoration",
            json!({"line":"underline","thickness":"from-font"}),
            ".thickness",
        ),
        (
            "textDecoration",
            json!({"line":"underline","offset":1001}),
            ".offset",
        ),
        (
            "textDecoration",
            json!({"line":"underline","color":"red"}),
            ".color",
        ),
        (
            "textDecoration",
            json!({"line":"underline","color":{"tokenId":"line"}}),
            ".color",
        ),
        (
            "textDecoration",
            json!({"line":"underline","skipInk":"auto"}),
            ".skipInk",
        ),
        (
            "textDecoration",
            json!({"line":"underline","width":2}),
            ".width",
        ),
        (
            "textDecoration",
            json!({"line":"line-through","offset":2}),
            ".offset",
        ),
        (
            "textDecoration",
            json!({"line":"line-through","skipInk":true}),
            ".skipInk",
        ),
    ] {
        let (code, at, message) = refused(json!({key:value}));
        assert_eq!(
            (code.as_str(), at),
            ("VALIDATION_FAILED", format!("{key}{field}")),
            "{message}"
        );
    }
    let (_, _, message) = refused(json!({"fontVariations":{"wght":500}}));
    assert_eq!(message, "'wght' is not set here; set fontWeight instead");
    let (_, _, message) = refused(json!({"textDecoration":{"line":"underline","skipInc":true}}));
    assert!(message.ends_with("did you mean 'skipInk'?"), "{message}");
}

#[test]
fn an_axis_has_to_be_one_of_the_font_and_the_value_on_it() {
    let (code, field, message) = refused(json!({"fontVariations":{"GRAD":50}}));
    assert_eq!(
        (code.as_str(), field.as_str()),
        ("FONT_AXIS_MISSING", "fontVariations.GRAD")
    );
    assert_eq!(
        message,
        "Font `wide` has no axis `GRAD`; it has wdth 62.5..100, slnt -10..0"
    );
    let (code, _, message) = refused(json!({"fontId":"static","fontVariations":{"wdth":85}}));
    assert_eq!(code, "FONT_AXIS_MISSING");
    assert_eq!(
        message,
        "Font `static` has no axis `wdth`; it has none to set"
    );
    for beyond in [62.0, 100.5] {
        let (code, field, message) = refused(json!({"fontVariations":{"wdth":beyond}}));
        assert_eq!(
            (code.as_str(), field.as_str()),
            ("VALIDATION_FAILED", "fontVariations.wdth")
        );
        assert_eq!(message, "`wdth` of font `wide` goes from 62.5 to 100");
    }
    // Nobody knows the axes of a font that was imported before they were recorded: the scene says it.
    price(json!({"fontId":"old","fontVariations":{"GRAD":50}})).unwrap();

    // Whatever chooses another font for the text finds it too.
    let set = merge("price", json!({"fontVariations":{"wdth":85}}));
    let bold = merge(
        "price",
        json!({"fontId":null,"fontFamily":"Face","fontWeight":700}),
    );
    let error = commit(&[set.clone(), bold]).err().unwrap();
    assert_eq!(error.code, "FONT_AXIS_MISSING");
    let light = merge(
        "price",
        json!({"fontId":null,"fontFamily":"Face","fontWeight":300}),
    );
    commit(&[set, light]).unwrap();
}

#[test]
fn other_names_for_them_are_understood() {
    for (names, key) in [
        (
            &[
                "openTypeFeatures",
                "fontFeatureSettings",
                "font-feature-settings",
                "tabularNums",
                "fontVariantNumeric",
            ][..],
            "fontFeatures",
        ),
        (
            &["fontVariationSettings", "axes", "fontvariation"],
            "fontVariations",
        ),
        (&["underline", "textDecorationStyle"], "textDecoration"),
    ] {
        for name in names {
            let error = price(json!({*name:1})).err().unwrap();
            let suggestion = error.node.and_then(|node| node.suggestion);
            assert_eq!(suggestion.as_deref(), Some(key), "{name}");
        }
    }
}

#[test]
fn tokens_follow_the_theme() {
    let props = json!({"fontFeatures":{"tnum":{"tokenId":"tabular"},"liga":0},
        "fontVariations":{"wdth":{"tokenId":"narrow"}},
        "textDecoration":{"line":"underline","thickness":{"tokenId":"line"},
            "offset":{"tokenId":"tabular"},"color":{"tokenId":"ink"}}});
    let ops = [merge("price", props)];
    let day = resolved(&ops, "default", "price");
    // The number of a token may be written as 1.0; a feature is an integer.
    assert_eq!(day["fontFeatures"].to_string(), r#"{"liga":0,"tnum":1}"#);
    assert_eq!(day["fontVariations"], json!({"wdth":85}));
    let line = json!({"line":"underline","thickness":2,"offset":1.0,"color":"#111111"});
    assert_eq!(day["textDecoration"], line);
    let night = resolved(&ops, "night", "price");
    assert_eq!(night["fontFeatures"]["tnum"], 0);
    assert_eq!(night["fontVariations"]["wdth"], 62.5);
    assert_eq!(night["textDecoration"]["color"], "#eeeeee");
    // What they are when resolved is what a scene is computed from.
    for props in [day, night] {
        let _: fagent_layout::Props = serde_json::from_value(props).unwrap();
    }
}

fn style(value: Value) -> Operation {
    let style = json!({"id":"figures","name":"Figures","kind":"text","value":value});
    Operation::UpsertStyle {
        style: serde_json::from_value(style).unwrap(),
    }
}

#[test]
fn a_text_style_has_them_and_a_node_replaces_each_as_a_whole() {
    let look = json!({"fontFeatures":{"tnum":1,"zero":1},"fontVariations":{"wdth":{"tokenId":"narrow"}},
        "textDecoration":{"line":"underline","color":{"tokenId":"ink"}}});
    let used = |props: Value| [style(look.clone()), merge("price", props)];
    let props = resolved(&used(json!({"styleId":"figures"})), "default", "price");
    assert_eq!(props["fontFeatures"], json!({"tnum":1,"zero":1}));
    assert_eq!(props["fontVariations"], json!({"wdth":85}));
    assert_eq!(
        props["textDecoration"],
        json!({"line":"underline","color":"#111111"})
    );
    let own = json!({"styleId":"figures","fontFeatures":{"liga":0},"textDecoration":"none"});
    let props = resolved(&used(own), "default", "price");
    assert_eq!(props["fontFeatures"], json!({"liga":0}));
    assert_eq!(props["textDecoration"], "none");

    for bad in [
        json!({"fontFeatures":{"tnum":2.5}}),
        json!({"fontVariations":{"opsz":1}}),
        json!({"textDecoration":{"line":"underline","color":{"tokenId":"line"}}}),
        json!({"textDecoration":{"line":"underline","color":{"styleId":"other"}}}),
    ] {
        assert!(commit(&[style(bad.clone())]).is_err(), "{bad}");
    }
    // The font is that of the text.
    let slanted = style(json!({"fontVariations":{"GRAD":1}}));
    commit(std::slice::from_ref(&slanted)).unwrap();
    let error = commit(&[slanted, merge("price", json!({"styleId":"figures"}))])
        .err()
        .unwrap();
    assert_eq!(error.code, "FONT_AXIS_MISSING");
}

#[test]
fn an_override_replaces_tags_and_changes_a_decoration_by_key() {
    let after = |overrides: Value| resolved(&[instance(overrides)], "default", "use/amount");
    let master = after(json!({}));
    assert_eq!(master["fontFeatures"], json!({"tnum":1}));
    let changed = after(
        json!({"fontFeatures":{"onum":1},"fontVariations":{"wdth":70},
        "textDecoration":{"color":{"tokenId":"ink"},"skipInk":true}}),
    );
    assert_eq!(changed["fontFeatures"], json!({"onum":1}));
    assert_eq!(changed["fontVariations"], json!({"wdth":70}));
    let line = json!({"line":"underline","style":"dotted","color":"#111111","skipInk":true});
    assert_eq!(changed["textDecoration"], line);
    assert_eq!(
        after(json!({"textDecoration":"none"}))["textDecoration"],
        "none"
    );

    for (overrides, code) in [
        (json!({"fontVariations":{"GRAD":1}}), "FONT_AXIS_MISSING"),
        (json!({"fontFeatures":{"tnum":256}}), "VALIDATION_FAILED"),
        // Which font it is stays the master's business.
        (json!({"fontId":"static"}), "VALIDATION_FAILED"),
    ] {
        let error = commit(&[instance(overrides.clone())]).err().unwrap();
        assert_eq!(error.code, code, "{overrides}");
        let field = error.field.unwrap();
        assert!(field.starts_with("props.overrides.amount."), "{field}");
    }
}

/// Whether its line is written alone or in an object: a second edit makes the one of the other.
#[test]
fn an_override_with_a_line_is_a_look_of_its_own() {
    let wavy = json!({"line":"underline","style":"wavy","thickness":4,"offset":3,"skipInk":true});
    let master = || merge("amount", json!({"textDecoration":wavy}));
    let after = |edits: &[Value]| {
        let mut writes = vec![master(), instance(json!({}))];
        let edit = |look: &Value| {
            merge(
                "use",
                json!({"overrides":{"amount":{"textDecoration":look}}}),
            )
        };
        writes.extend(edits.iter().map(edit));
        resolved(&writes, "default", "use/amount")["textDecoration"].clone()
    };
    let red = json!({"color":"#ff0000"});
    let line = |line: &str| json!({"line":line});
    assert_eq!(after(&[json!("underline")]), "underline");
    for first in [json!("underline"), line("underline")] {
        let expected = json!({"line":"underline","color":"#ff0000"});
        assert_eq!(after(&[first, red.clone()]), expected);
    }
    let through = json!({"line":"line-through","color":"#ff0000"});
    assert_eq!(after(&[red.clone(), through.clone()]), through);
    assert_eq!(after(&[json!("line-through"), red.clone()]), through);
    // Without a line it stays a change of the master's look, also after a line of its own is gone.
    let mut own = wavy.clone();
    own["color"] = json!("#ff0000");
    assert_eq!(after(std::slice::from_ref(&red)), own);
    let gone = json!({"line":null});
    assert_eq!(after(&[json!("underline"), red.clone(), gone]), own);
}

#[test]
fn the_outer_instance_colors_the_line_that_the_inner_one_has() {
    let wavy = json!({"line":"underline","style":"wavy","thickness":4});
    let drawn = |inner: Value, outer: Value| {
        let create = |id: &str, kind: &str, parent: &str, props: Value| -> Operation {
            serde_json::from_value(
                json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props}),
            )
            .unwrap()
        };
        let frame = json!({"component":{"name":"Shell"},"width":200,"height":40});
        let writes = [
            merge("amount", json!({"textDecoration":wavy})),
            create("shell", "frame", "library", frame),
            create(
                "in",
                "instance",
                "shell",
                json!({"componentId":"row",
                "overrides":{"amount":{"textDecoration":inner}}}),
            ),
            create(
                "out",
                "instance",
                "card",
                json!({"componentId":"shell",
                "overrides":{"in/amount":{"textDecoration":outer}}}),
            ),
        ];
        resolved(&writes, "default", "out/in/amount")["textDecoration"].clone()
    };
    let red = json!({"color":"#ff0000"});
    let plain = json!({"line":"underline","color":"#ff0000"});
    assert_eq!(drawn(json!("underline"), red.clone()), plain);
    assert_eq!(drawn(json!({"line":"underline"}), red.clone()), plain);
    let thin = json!({"line":"underline","style":"wavy","thickness":1,"color":"#ff0000"});
    assert_eq!(drawn(json!({"thickness":1}), red.clone()), thin);
    assert_eq!(drawn(red, json!("underline")), "underline");
}

/// As a node's own value does, whichever key it is.
#[test]
fn a_decoration_replaces_that_of_a_text_style_whole() {
    let style = json!({"op":"upsert_style","style":{"id":"wavy","name":"Wavy","kind":"text",
        "value":{"textDecoration":{"line":"underline","style":"wavy"}}}});
    let style: Operation = serde_json::from_value(style).unwrap();
    let with = |more: Value, at: &str| {
        let mut change = json!({"styleId":"wavy"});
        if at == "price" {
            change["textDecoration"] = more.clone();
        }
        let mut writes = vec![style.clone(), merge(at, change)];
        if at == "amount" {
            writes.insert(1, merge("amount", json!({"textDecoration":null})));
            writes.push(instance(json!({"textDecoration":more})));
        }
        writes
    };
    for (at, shown) in [("price", "price"), ("amount", "use/amount")] {
        let line = json!({"line":"underline","color":"#ff0000"});
        let props = resolved(&with(line.clone(), at), "default", shown);
        assert_eq!(props["textDecoration"], line, "{at}");
        let error = commit(&with(json!({"color":"#ff0000"}), at)).err().unwrap();
        assert!(
            error.message.contains("line is required"),
            "{}",
            error.message
        );
        assert!(
            error.message.contains("of a text style"),
            "{}",
            error.message
        );
    }
}

#[test]
fn a_token_of_another_type_is_refused_with_the_right_one() {
    for (key, token, wanted) in [
        ("thickness", "tabular", "dimension"),
        ("offset", "line", "number"),
        ("color", "line", "color"),
    ] {
        let look = json!({"line":"underline",key:{"tokenId":token}});
        let error = commit(&[merge("price", json!({"textDecoration":look}))]);
        let error = error.err().unwrap();
        assert_eq!(error.field, Some(format!("textDecoration.{key}")));
        let end = format!("which takes a {wanted} token");
        assert!(error.message.ends_with(&end), "{}", error.message);
    }
}

#[test]
fn a_merge_write_changes_single_tags_and_keys() {
    let first = json!({"fontFeatures":{"tnum":1,"liga":0},"textDecoration":{"line":"underline","style":"wavy"}});
    let then = json!({"fontFeatures":{"liga":null,"zero":1},"textDecoration":{"style":null,"thickness":3}});
    let props = resolved(
        &[merge("price", first), merge("price", then)],
        "default",
        "price",
    );
    assert_eq!(props["fontFeatures"], json!({"tnum":1,"zero":1}));
    assert_eq!(
        props["textDecoration"],
        json!({"line":"underline","thickness":3})
    );
    // A string is a look, too: one that is only a line.
    let red = json!({"textDecoration":{"color":"#ff0000"}});
    let line = json!({"textDecoration":"line-through"});
    let props = resolved(
        &[merge("price", line), merge("price", red)],
        "default",
        "price",
    );
    let through = json!({"line":"line-through","color":"#ff0000"});
    assert_eq!(props["textDecoration"], through);
}

#[test]
fn only_text_takes_them_and_no_state_or_breakpoint() {
    for (key, value) in [
        ("fontFeatures", json!({"tnum":1})),
        ("fontVariations", json!({"wdth":85})),
        ("textDecoration", json!({"line":"underline"})),
    ] {
        let error = commit(&[merge("card", json!({key:value}))]).err().unwrap();
        assert_eq!(error.field, Some(format!("props.{key}")));
        for (props, field) in [
            (
                json!({"states":{"hover":{key:value}}}),
                format!("props.states.hover.{key}"),
            ),
            (
                json!({"responsive":[{"maxWidth":400,"props":{key:value}}]}),
                format!("props.responsive[0].props.{key}"),
            ),
        ] {
            assert_eq!(refused(props).1, field);
        }
    }
}
