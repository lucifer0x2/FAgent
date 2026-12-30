//! References among the other failures of a batch: one is told only when it is missing however
//! the rest of the batch is corrected, and with the operation that has to change.
mod support;

use fagent_node_memory::Operation;
use fagent_scene_input::NodeKind;
use serde_json::{json, Value};
use support::failures::*;
use support::scenario::{base, token};
use support::*;

/// `(operation, missing ID)` of every other failure that is a missing reference, and how many
/// others there are.
fn missing(prefix: &[Operation], ops: &[Operation]) -> (Vec<(usize, String)>, usize) {
    let error = base(prefix).apply(ops).expect_err("rejected");
    let others = error.node.map(|node| node.others).unwrap_or_default();
    let count = others.len();
    let found = others.into_iter().filter_map(|error| {
        let key = error.node?.missing?;
        Some((error.op_index.expect("index"), key))
    });
    (found.collect(), count)
}

fn fill(id: &str) -> Value {
    json!({"m1t": {"fill": {"tokenId": id}}})
}

fn color(id: &str) -> Operation {
    token(id, "color", json!("#000"))
}

fn at(index: usize, key: &str) -> (Vec<(usize, String)>, usize) {
    (vec![(index, key.to_owned())], 1)
}

const NONE: (Vec<(usize, String)>, usize) = (Vec::new(), 0);

/// Overrides are looked up when the batch ends, so they may name what comes later.
#[test]
fn an_override_may_name_a_later_token() {
    let bad = || json!({"opacity": 2});
    // Correcting the opacity alone makes this batch valid.
    let ops = [instance("i3", fill("later"), bad()), color("later")];
    assert_eq!(missing(&[], &ops), NONE);
    let ops = [instance("i3", fill("later"), json!({})), color("later")];
    base(&[]).apply(&ops).expect("valid");
    // Nothing creates this one, and it is told although its own operation failed.
    let ops = [instance("i3", fill("nope"), bad()), color("later")];
    assert_eq!(missing(&[], &ops), at(0, "token:nope"));
    // The operation that would create it failed too.
    let wrong = token("later", "color", json!("#12"));
    let ops = [instance("i3", fill("later"), bad()), wrong];
    let found = failures(&[], &ops);
    assert_eq!(
        found.iter().map(|f| f.0).collect::<Vec<_>>(),
        [Some(0), Some(1)]
    );
    assert!(
        found[1].1.contains("hex") || found[1].1.contains('#'),
        "{found:?}"
    );
    // A property of the instance itself is looked up by the operation: too early is missing.
    let props = json!({"bogus": 1, "fill": {"tokenId": "later"}});
    let ops = [instance("i3", json!({}), props), color("later")];
    assert_eq!(missing(&[], &ops), at(0, "token:later"));
}

/// What a failed operation wrote in overrides may be taken away again after it.
#[test]
fn overrides_written_again_or_deleted_are_not_judged() {
    let bad = || instance("i3", fill("nope"), json!({"opacity": 2}));
    let later = [
        update("i3", json!({"overrides": fill("nope2")}), false),
        delete("i3"),
        delete("f1"),
        instance("i3", json!({}), json!({})),
    ];
    for op in later {
        let ops = [bad(), op.clone()];
        let (found, _) = missing(&[], &ops);
        assert!(
            !found.contains(&(0, "token:nope".into())),
            "{op:?}: {found:?}"
        );
    }
    let ops = [
        bad(),
        update("i3", json!({"x": 1}), false),
        delete("g"),
        reparent("a", "f2"),
    ];
    assert_eq!(missing(&[], &ops), at(0, "token:nope"));
    let ops = [bad(), reparent("f1", "p2"), delete("p1")];
    assert_eq!(missing(&[], &ops).0, []);
}

/// The operation to correct is the last one that wrote the reference where it stands.
#[test]
fn a_merge_on_another_target_keeps_the_overrides_of_a_failed_operation() {
    let bad = || instance("i3", fill("nope"), json!({"opacity": 2}));
    let merge = |overrides: Value| update("i3", json!({"overrides": overrides}), true);
    let other = json!({"m1n": {"opacity": 0.5}});
    assert_eq!(
        missing(&[], &[bad(), merge(other.clone())]).0,
        at(0, "token:nope").0
    );
    for later in [
        json!({"m1n": {"opacity": 0.5}, "m1t": {"fill": null}}),
        Value::Null,
    ] {
        let (found, _) = missing(&[], &[bad(), merge(later.clone())]);
        assert!(
            !found.contains(&(0, "token:nope".into())),
            "{later}: {found:?}"
        );
    }
    let whole = update("i3", json!({"overrides": other}), false);
    let (found, _) = missing(&[], &[bad(), whole]);
    assert!(!found.contains(&(0, "token:nope".into())), "{found:?}");
}

#[test]
fn the_operation_that_wrote_an_override_is_told() {
    let prefix = [instance("i3", json!({}), json!({}))];
    let failed = || rect("r", "f1", json!({"opacity": 2}));
    let rename = || update("i3", json!({"name": "Card"}), false);
    let write = |id: &str, merge| update("i3", json!({"overrides": fill(id)}), merge);
    let ops = [failed(), rename(), write("nope", false), rename()];
    assert_eq!(missing(&prefix, &ops), at(2, "token:nope"));
    // Written twice: correcting the first alone changes nothing.
    let ops = [failed(), write("nope", false), write("nope", true)];
    assert_eq!(missing(&prefix, &ops), at(2, "token:nope"));
    // Written in two places, of which one is taken back: the other is the mistake.
    let other = |id: &str| json!({"m1t": {"stroke": {"color": {"tokenId": id}}}});
    let ops = [
        failed(),
        write("nope", true),
        update("i3", json!({"overrides": other("nope")}), true),
        update("i3", json!({"overrides": {"m1t": {"stroke": null}}}), true),
    ];
    assert_eq!(missing(&prefix, &ops), at(1, "token:nope"));
    // Overwritten references are gone, and the first of two instances is the one told.
    let ops = [
        failed(),
        write("gone", false),
        instance("i4", fill("nope"), json!({})),
        write("nope", false),
    ];
    assert_eq!(missing(&prefix, &ops), at(2, "token:nope"));
}

/// A reference in a property the node does not take goes away with the property.
#[test]
fn a_reference_in_a_property_that_is_not_taken_is_not_judged() {
    let token = || json!({"tokenId": "nope"});
    for props in [
        json!({"bogus": [{"componentId": "nope"}, token()]}),
        json!({"text": "T", "lineHeight": token()}),
        json!({"fill": {"componentId": "nope", "fontId": "nope"}}),
    ] {
        let ops = [
            rect("a1", "f1", json!({"opacity": 2})),
            rect("a2", "f1", props.clone()),
        ];
        let (found, count) = missing(&[], &ops);
        assert_eq!((found, count), (vec![], 1), "{props}");
    }
    let bogus = json!({"m1t": {"bogus": token()}});
    let ops = [instance("i3", bogus, json!({"opacity": 2}))];
    assert_eq!(missing(&[], &ops), NONE);
}

/// The image of a paint has to exist in a node, in overrides and in a style alike.
#[test]
fn a_paint_names_its_missing_image() {
    let image = json!({"type": "image", "assetId": "nope"});
    let bad = json!({"opacity": 2});
    let failed = || rect("r", "f1", bad.clone());
    let mut filled = bad.clone();
    filled["fill"] = image.clone();
    let ops = [failed(), rect("a1", "f1", filled.clone())];
    assert_eq!(missing(&[], &ops), at(1, "asset:nope"));
    let overrides = json!({"m1t": {"fill": image}});
    let ops = [instance("i3", overrides, bad.clone())];
    assert_eq!(missing(&[], &ops), at(0, "asset:nope"));
    // Its name is too long, so the operation fails before anybody looks at its value.
    let style = |value: &Value| Operation::UpsertStyle {
        style: serde_json::from_value(
            json!({"id": "photo", "name": "P".repeat(300), "kind": "fill", "value": value}),
        )
        .unwrap(),
    };
    // The name is one failure, the image another.
    let (found, count) = missing(&[], &[failed(), style(&image)]);
    assert_eq!((found, count), (at(1, "asset:nope").0, 2));
    // That of a text style, and of a stroke.
    let (found, _) = missing(&[], &[failed(), style(&json!({"fill": image}))]);
    assert_eq!(found, at(1, "asset:nope").0);
    let (found, _) = missing(&[], &[failed(), style(&json!(["#fff", image]))]);
    assert_eq!(found, at(1, "asset:nope").0, "one of a list");
    let mut stroked = bad.clone();
    stroked["stroke"] = json!({"color": image});
    let ops = [failed(), rect("a1", "f1", stroked)];
    assert_eq!(missing(&[], &ops), at(1, "asset:nope"));
    // A gradient takes none: the key goes, and what it names with it.
    filled["fill"]["type"] = json!("linear");
    let ops = [failed(), rect("a1", "f1", filled.clone())];
    assert_eq!(missing(&[], &ops).0, []);
    assert_eq!(missing(&[], &[failed(), style(&filled["fill"])]).0, []);
}

/// A copy of something a skipped operation changes holds that too.
#[test]
fn what_a_copy_would_have_held_is_not_missing() {
    let bad = json!({"opacity": 2});
    let ops = [
        create("new", NodeKind::Group, "g", bad),
        duplicate("g", "c-", None, None),
        update("c-new", json!({"x": 1}), false),
        rect("r", "c-new", json!({})),
    ];
    let found = failures(&[], &ops);
    assert_eq!(found.len(), 1, "{found:?}");
}

/// Where the instance would be deleted in the end, had an earlier operation not failed.
#[test]
fn overrides_in_an_uncertain_place_are_not_judged_when_something_is_deleted() {
    let moved = reparent_at("f1", "p2", Some(9));
    let props = json!({"componentId": "m1", "opacity": 2, "overrides": fill("nope")});
    let bad = create("i3", NodeKind::Instance, "g", props);
    let ops = [moved, bad, delete("p2")];
    assert_eq!(missing(&[], &ops), NONE);
    assert_eq!(missing(&[], &ops[..2]), at(1, "token:nope"));
}

/// Following the suggestion would make an alias of itself, or a component inside itself.
#[test]
fn what_is_being_written_is_not_suggested() {
    let master = json!({"width": 10, "height": 10, "component": {"name": "Card"}});
    let prefix = [
        token("brand-600", "color", json!("#000")),
        create("card", NodeKind::Frame, "f1", master),
    ];
    let bad = create("bad", NodeKind::Group, "f1", json!({"opacity": 2}));
    let instance = |id: &str, parent: &str| {
        let props = json!({"componentId": "cards", "opacity": 2});
        create(id, NodeKind::Instance, parent, props)
    };
    for (op, near) in [
        (
            token("brand-600", "color", json!({"aliasId": "brand-500"})),
            None,
        ),
        (instance("i3", "card"), None),
        (instance("i3", "f2"), Some("card")),
    ] {
        let ops = [bad.clone(), op];
        let error = base(&prefix).apply(&ops).expect_err("rejected");
        let others = error.node.expect("context").others;
        let missing = others.into_iter().filter_map(|error| error.node);
        let missing: Vec<_> = missing.filter(|node| node.missing.is_some()).collect();
        let [node] = missing.as_slice() else {
            panic!("{missing:?}");
        };
        assert_eq!(node.suggestion.as_deref(), near, "{node:?}");
    }
}
