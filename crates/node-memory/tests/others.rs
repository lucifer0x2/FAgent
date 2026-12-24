//! The other failures a rejection carries (`NodeErrorContext::others`): each belongs to an
//! operation that fails the same way whether or not the first failure is fixed, and none is
//! a consequence of another.
mod support;

use fagent_node_memory::Operation;
use fagent_scene_input::{NodeKind, MAX_FAILURES};
use serde_json::json;
use support::failures::*;
use support::scenario::{style, token};
use support::*;

/// The operation indexes only.
fn indexes(ops: &[Operation]) -> Vec<usize> {
    let failures = failures(&[], ops).into_iter();
    failures.map(|(index, _)| index.expect("index")).collect()
}

#[test]
fn independent_failures_come_in_operation_order() {
    let ops = [
        rect("r1", "f1", json!({"opacity": 2})),
        rect("r2", "f1", json!({"width": 10})),
        update("c", json!({"fontSize": 0}), false),
        rect("r3", "gone", json!({})),
        token("t", "color", json!("#12")),
        style("s", "fill", json!({"tokenId": "nope"})),
        update("missing", json!({"x": 1}), false),
    ];
    assert_eq!(indexes(&ops), [0, 2, 3, 4, 5, 6]);
}

#[test]
fn consequences_are_left_out() {
    let bad = json!({"opacity": 2});
    let group = |id: &str, parent: &str, props| create(id, NodeKind::Group, parent, props);
    // Children of a node that failed, and edits of it and of what it holds.
    let ops = [
        group("g1", "f1", bad.clone()),
        group("g2", "g1", json!({})),
        rect("r", "g2", json!({})),
        update("g1", json!({"x": 1}), false),
        reparent("a", "g1"),
    ];
    assert_eq!(indexes(&ops), [0]);
    // A token or style that failed, directly and through a style and an alias; its theme.
    let ops = [
        token("ink", "color", json!("red")),
        style("body", "fill", json!({"tokenId": "ink"})),
        token("alias", "color", json!({"aliasId": "ink"})),
        rect("r1", "f1", json!({"styleId": "body"})),
        rect("r2", "f1", json!({"fill": {"tokenId": "alias"}})),
        group("r4", "f1", json!({"theme": "dark"})),
    ];
    assert_eq!(indexes(&ops), [0]);
    // Sibling counts after a failed create, a reused ID after a failed delete, an ID the
    // failed copy would have made.
    let ops = [
        rect("r1", "f1", bad.clone()),
        reorder("a", 5),
        delete("m1"),
        create("m1t", NodeKind::Group, "f1", json!({})),
        duplicate("gone", "copy-", None, None),
        update("copy-g", json!({"x": 1}), false),
    ];
    assert_eq!(indexes(&ops), [0, 2, 4]);
    // An instance of a master whose descendant failed.
    let ops = [
        rect("m2r", "m2", bad),
        create(
            "i3",
            NodeKind::Instance,
            "f1",
            json!({"componentId": "m2", "opacity": 3}),
        ),
    ];
    assert_eq!(indexes(&ops), [0]);
}

#[test]
fn a_missing_reference_counts_once_and_even_in_dependent_operations() {
    let color = |id: &str| json!({"fill": {"tokenId": id}});
    let ops = [
        create("g1", NodeKind::Group, "f1", json!({"opacity": 2})),
        rect("r1", "g1", color("inkk")),
        rect("r2", "g1", color("inkk")),
        rect("r3", "f1", color("inkk")),
        rect(
            "r4",
            "f1",
            json!({"styleId": "bodyy", "fill": {"tokenId": "other"}}),
        ),
    ];
    let ink = token("ink", "color", json!("#000"));
    let found = failures(&[ink], &ops);
    let at: Vec<_> = found.iter().map(|(index, _)| index.unwrap()).collect();
    assert_eq!(at, [0, 1, 4, 4], "{found:?}");
    assert!(found[1].1.contains("`inkk`") && found[1].1.contains("did you mean `ink`?"));
    // An override's reference is checked at the end of the batch, without an index.
    let instance = |id: &str, token: &str| {
        let overrides = json!({"m1t": {"fill": {"tokenId": token}}});
        let props = json!({"componentId": "m1", "overrides": overrides});
        create(id, NodeKind::Instance, "f1", props)
    };
    let ops = [
        instance("i3", "one"),
        instance("i4", "two"),
        instance("i5", "one"),
    ];
    let found = failures(&[], &ops);
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!((found[0].0, found[1].0), (None, Some(1)));
    assert!(found[1].1.contains("`two`"));
}

#[test]
fn a_font_family_is_missing_once() {
    let text = |id: &str| {
        let props = json!({"text": "T", "fontFamily": "Inter", "fontSize": 12, "lineHeight": 16});
        create(id, NodeKind::Text, "f1", props)
    };
    assert_eq!(indexes(&[text("t1"), text("t3"), text("t4")]), [0]);
}

#[test]
fn others_are_bounded() {
    let ops: Vec<_> = (0..30)
        .map(|i| rect(&format!("r{i}"), "f1", json!({"opacity": 2})))
        .collect();
    let found = indexes(&ops);
    assert_eq!(found, (0..=MAX_FAILURES).collect::<Vec<_>>());
}
