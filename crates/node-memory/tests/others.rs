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

fn note(id: &str, node: &str) -> Operation {
    Operation::CreateNote {
        id: id.into(),
        node_id: node.into(),
        text: "Look".into(),
        author: None,
    }
}

fn update_note(id: &str, node: Option<&str>) -> Operation {
    Operation::UpdateNote {
        id: id.into(),
        text: Some("Done".into()),
        resolved: None,
        node_id: node.map(Into::into),
    }
}

/// The operation indexes of what `ops` is told after `prefix`.
fn indexes_after(prefix: &[Operation], ops: &[Operation]) -> Vec<usize> {
    let failures = failures(prefix, ops).into_iter();
    failures.map(|(index, _)| index.expect("index")).collect()
}

/// New frame, the content moved into it, the old frame deleted, the content edited: had the
/// move happened, the content would not have gone with the old frame.
#[test]
fn what_a_failed_move_would_have_saved_is_not_missing() {
    let size = |opacity: usize| json!({"width": 10, "height": 10, "opacity": opacity});
    let edits = [
        delete("f1"),
        update("gt", json!({"name": "Title"}), true),
        update_note("n1", None),
        rect("r", "g", json!({})),
        create("i3", NodeKind::Instance, "g", json!({"componentId": "gm"})),
        create("gt", NodeKind::Group, "f2", json!({})),
        // This is wrong whatever becomes of them.
        update("t2", json!({"opacity": 2}), true),
    ];
    let master = json!({"width": 10, "height": 10, "component": {"name": "GM"}});
    let prefix = [create("gm", NodeKind::Frame, "g", master), note("n1", "gt")];
    // The frame it would have moved to failed, or the move itself did.
    let mut ops = vec![
        create("f3", NodeKind::Frame, "p2", size(2)),
        reparent("g", "f3"),
    ];
    ops.extend(edits.clone());
    assert_eq!(indexes_after(&prefix, &ops), [0, 8]);
    let mut ops = vec![reparent_at("g", "f2", Some(9))];
    ops.extend(edits);
    assert_eq!(indexes_after(&prefix, &ops), [0, 7]);
}

/// That a component may have one more instance does not excuse a delete that has another.
#[test]
fn a_delete_in_use_is_told_whatever_else_would_use_it() {
    let instance = |id: &str, opacity: usize| {
        let props = json!({"componentId": "m1", "opacity": opacity});
        create(id, NodeKind::Instance, "f2", props)
    };
    assert_eq!(indexes(&[instance("i3", 2), delete("m1")]), [0, 1]);
}

/// A failed delete would have freed the IDs of the notes on what it deletes.
#[test]
fn a_note_that_a_failed_delete_would_have_removed_is_not_in_the_way() {
    let prefix = [note("n1", "m1nt"), note("n2", "a")];
    let ops = [
        delete("m1"),
        note("n1", "a"),
        rect("n1", "f1", json!({})),
        note("n2", "b"),
    ];
    assert_eq!(indexes_after(&prefix, &ops), [0, 3]);
}

/// A virtual node depends on every instance and master on its path.
#[test]
fn a_node_of_a_nested_instance_depends_on_its_own_master() {
    let nested = create("mi", NodeKind::Instance, "m2", json!({"componentId": "m1"}));
    let ops = [
        rect("m1r", "m1", json!({"opacity": 2})),
        note("n1", "i2/mi/m1r"),
        update_note("n2", Some("i2/mi/m1r")),
        note("n3", "i2/mi"),
        note("n4", "i2/nope"),
    ];
    // Nothing is uncertain on the way to the last one.
    assert_eq!(indexes_after(&[nested, note("n2", "a")], &ops), [0, 4]);
}

/// An operation that was applied may fail once the ones before it are corrected: what it did
/// is no ground to report a later one.
#[test]
fn what_an_operation_did_that_may_fail_once_corrected_is_uncertain() {
    let master = json!({"width": 10, "height": 10, "component": {"name": "GM"}});
    let instance = |id: &str, props| create(id, NodeKind::Instance, "f2", props);
    let dusk = json!({"default": "#000", "themes": {"dusk": "#111"}});
    let prefix = [
        token("ink", "color", dusk),
        create("box", NodeKind::Group, "f1", json!({})),
        create("gm", NodeKind::Frame, "box", master),
        note("n2", "c"),
    ];
    let used = instance("i3", json!({"componentId": "gm"}));
    let gone = || update("gm", json!({"name": "Gone"}), true);
    let cases = [
        // The delete of a component that a failed operation would have used.
        vec![
            instance("i4", json!({"componentId": "gm", "opacity": 2})),
            delete("gm"),
            gone(),
        ],
        vec![
            duplicate("i3", "copy-", None, Some(99)),
            delete("i3"),
            delete("gm"),
            gone(),
        ],
        // That an instance uses which a failed move would have saved.
        vec![
            reparent_at("f2", "p1", Some(99)),
            delete("p2"),
            delete("gm"),
            gone(),
        ],
        // That it goes on using: without the theme, it cannot change.
        vec![
            token("ink", "color", json!("#12")),
            update("i3", json!({"componentId": "m2", "theme": "dusk"}), true),
            delete("gm"),
            gone(),
        ],
        // It would not have been in there.
        vec![
            reparent_at("gm", "f2", Some(99)),
            reparent("box", "g"),
            delete("g"),
        ],
        // A note on something that would be gone.
        vec![
            delete("m1"),
            note("n1", "m1t"),
            update_note("n1", Some("a")),
            note("n1", "b"),
        ],
        // The same for a node, where it is, moved away, and moved there with a note.
        vec![
            delete("m1"),
            rect("r1", "m1", json!({})),
            rect("r1", "f2", json!({})),
        ],
        vec![
            delete("m1"),
            rect("r1", "m1", json!({})),
            reparent("r1", "f1"),
            rect("r1", "f2", json!({})),
        ],
        vec![
            delete("m1"),
            reparent("c", "m1"),
            delete("m1"),
            note("n2", "b"),
        ],
        vec![
            delete("m1"),
            reparent("c", "m1"),
            delete("m1"),
            rect("n2", "f2", json!({})),
        ],
    ];
    for (case, ops) in cases.iter().enumerate() {
        let mut prefix = prefix.to_vec();
        prefix.extend((case > 0).then(|| used.clone()));
        assert_eq!(indexes_after(&prefix, ops), [0], "case {case}");
    }
}
