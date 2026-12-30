//! One scenario per end-of-batch delta rule and dependency path for tokens, styles and
//! themes, each checked against the reference (`Candidate::apply` per operation + full
//! `validate()`): the batch is rejected for the error the closure must reach, with the
//! same code and field, or accepted when the batch repairs what it broke.
mod support;

use fagent_scene_input::NodeKind;
use serde_json::json;
use support::scenario::*;
use support::*;

#[test]
fn a_size_token_change_reaches_descendants() {
    let mut state = base(&[
        token("dim", "dimension", json!(100)),
        update("f1", json!({"width": {"tokenId": "dim"}}), true),
        create(
            "w",
            NodeKind::Frame,
            "f1",
            json!({"width": "fill", "height": 10,
            "layout": {"mode": "row", "wrap": true}}),
        ),
    ]);
    judge(
        &mut state,
        &[token("dim", "dimension", json!(0))],
        fails("width"),
    );
    judge(&mut state, &[token("dim", "dimension", json!(50))], ACCEPT);
}

#[test]
fn a_size_token_reached_through_an_alias_and_a_theme_branch() {
    let mut state = base(&[
        token("dim", "dimension", json!(100)),
        token("alias", "dimension", json!({"aliasId": "dim"})),
        token(
            "dark",
            "color",
            json!({"default": "#000000", "themes": {"night": "#111111"}}),
        ),
        update("f1", json!({"width": {"tokenId": "alias"}}), true),
        create(
            "w",
            NodeKind::Frame,
            "f1",
            json!({"width": "fill", "height": 10,
            "layout": {"mode": "row", "wrap": true}}),
        ),
    ]);
    let night = json!({"default": 100, "themes": {"night": 0}});
    judge(
        &mut state,
        &[token("dim", "dimension", night)],
        fails("width"),
    );
}

#[test]
fn a_theme_scope_reaches_descendants_and_instances() {
    // Every node is checked under every declared theme, so a branch invalid for a node
    // can only exist where a scope pins another theme: here `dusk` on f1 and on m1.
    let size = json!({"default": 12, "themes": {"night": 0, "dusk": 12}});
    let mut state = base(&[
        token("size", "dimension", size),
        update("f1", json!({"theme": "dusk"}), true),
        update("m1", json!({"theme": "dusk"}), true),
        update("m1t", json!({"fontSize": {"tokenId": "size"}}), true),
        update("gt", json!({"fontSize": {"tokenId": "size"}}), true),
    ]);
    // `gt` (under g, under f1) and i1's copy of m1t resolve `night` once f1 or i1
    // scopes it.
    let night = json!({"theme": "night"});
    judge(
        &mut state,
        &[update("f1", night.clone(), true)],
        fails("fontSize"),
    );
    judge(
        &mut state,
        &[update("i1", night.clone(), true)],
        fails("fontSize"),
    );
    let repaired = [
        update("f1", night, true),
        update("gt", json!({"fontSize": 12}), true),
    ];
    // i1's root carries its master's `dusk` scope, so its copy of m1t keeps `dusk`.
    judge(&mut state, &repaired, ACCEPT);
}

#[test]
fn a_theme_no_token_declares_any_more_fails_its_scopes() {
    let mut state = base(&[
        token(
            "dark",
            "color",
            json!({"default": "#000000", "themes": {"night": "#111111"}}),
        ),
        update("f2", json!({"theme": "night"}), true),
    ]);
    let plain = token("dark", "color", json!("#000000"));
    judge(
        &mut state,
        std::slice::from_ref(&plain),
        Some(("UNKNOWN_THEME", Some("props.theme"))),
    );
    judge(
        &mut state,
        &[plain, update("f2", json!({"theme": null}), true)],
        ACCEPT,
    );
}

#[test]
fn a_style_change_reaches_its_users() {
    let mut state = base(&[
        style("s", "fill", json!("#ff0000")),
        update("a", json!({"styleId": "s"}), true),
    ]);
    let text = json!({"fontSize": 12});
    judge(&mut state, &[style("s", "text", text)], fails("styleId"));
}

/// A paint in a style may take its colors from others: who has it is a user of those too.
#[test]
fn a_style_change_reaches_the_users_of_styles_that_take_a_color_from_it() {
    let noise = || json!({"type": "noise", "colors": [{"styleId": "red"}]});
    let mesh = json!([[0, 0, {"styleId": "red"}], [1, 0, "#00ff00"], [0, 1, "#0000ff"]]);
    let solid = json!({"type": "solid", "color": {"styleId": "red"}});
    let (fill, as_style) = (
        json!({"fill": {"styleId": "grain"}}),
        json!({"styleId": "grain"}),
    );
    let line = json!({"stroke": {"color": {"styleId": "grain"}, "width": 2}});
    let text = json!({"fontSize": 12, "fill": noise()});
    let mesh = json!({"type": "mesh", "points": mesh});
    for (kind, value, node, props, field) in [
        ("fill", noise(), "a", fill.clone(), "fill.colors[0]"),
        ("fill", mesh, "a", fill, "fill.points[0]"),
        (
            "fill",
            json!(["#ffffff", solid]),
            "a",
            as_style.clone(),
            "fill[1].color",
        ),
        ("fill", noise(), "a", line, "fill.colors[0]"),
        ("text", text, "gt", as_style, "fill.colors[0]"),
    ] {
        let mut state = base(&[
            token("c", "color", json!("#ff0000")),
            style("red", "fill", json!({"tokenId": "c"})),
            style("grain", kind, value),
            update(node, props, true),
        ]);
        let gradient = json!({"type": "linear", "stops": [[0, "#ff0000"], [1, "#0000ff"]]});
        judge(&mut state, &[style("red", "fill", gradient)], fails(field));
        judge(
            &mut state,
            &[style("red", "fill", json!("#00ff00"))],
            ACCEPT,
        );
    }
}

#[test]
fn a_token_type_change_reaches_styles_using_it() {
    let mut state = base(&[
        token("c", "color", json!("#ff0000")),
        style("s", "fill", json!({"tokenId": "c"})),
    ]);
    let ops = [token("c", "dimension", json!(4))];
    judge(&mut state, &ops, fails("tokenId"));
}

#[test]
fn an_ancestor_responsive_entry_reaches_descendants() {
    // Task 58: a descendant's size checks run at the widths of its ancestors' entries.
    let mut state = base(&[
        create(
            "panel",
            NodeKind::Frame,
            "f1",
            json!({"width": 60, "height": 50, "layout": {"mode": "column"}}),
        ),
        create(
            "box",
            NodeKind::Rectangle,
            "panel",
            json!({"width": "50%", "height": 10}),
        ),
        create(
            "mp",
            NodeKind::Frame,
            "m1",
            json!({"width": 8, "height": 8}),
        ),
        create(
            "mb",
            NodeKind::Rectangle,
            "mp",
            json!({"width": "50%", "height": 2}),
        ),
    ]);
    let hug = |id: &str| {
        let list = json!([{"maxWidth": 600, "props": {"width": "hug"}}]);
        update(id, json!({"responsive": list}), true)
    };
    judge(&mut state, &[hug("panel")], fails("width"));
    judge(&mut state, &[hug("mp")], fails("width"));
    let fixed = json!({"responsive": [{"maxWidth": 600, "props": {"width": 4}}]});
    let repaired = [
        hug("panel"),
        update("box", fixed.clone(), true),
        hug("mp"),
        update("mb", fixed, true),
    ];
    judge(&mut state, &repaired, ACCEPT);
}

/// What the repeats of a root frame paint is known when a batch ends, wherever in it, in its instances or in
/// their master something was added.
#[test]
fn copies_are_counted_where_a_batch_adds_to_them() {
    let row = json!({"type": "linear", "count": 100, "offset": [1, 0]});
    let mut state = base(&[
        create("many", NodeKind::Group, "f1", json!({"repeat": row})),
        update("m1", json!({"width": 10, "height": 10}), true),
        create(
            "use",
            NodeKind::Instance,
            "many",
            json!({"componentId": "m1"}),
        ),
    ]);
    let boxes = |count: usize, parent: &str| -> Vec<_> {
        let own = |i| {
            let size = json!({"width": 1, "height": 1});
            create(&format!("{parent}-b{i}"), NodeKind::Rectangle, parent, size)
        };
        (0..count).map(own).collect()
    };
    judge(&mut state, &boxes(21, "many"), fails("repeat"));
    judge(&mut state, &boxes(10, "many"), ACCEPT);
    // Its master is on another page.
    judge(&mut state, &boxes(12, "m1"), fails("repeat"));
    judge(&mut state, &boxes(3, "m1"), ACCEPT);
    let glass = json!({"effects": [{"type": "backdrop-blur", "radius": 2}]});
    judge(&mut state, &[update("m1", glass, true)], fails("repeat"));
}
