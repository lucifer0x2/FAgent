//! Instance slots (Task 59) on the engine against the reference (`Candidate::apply` per
//! operation + full `validate()`): writes on slot content, the end-of-batch slot rules,
//! the read-only virtual slot node, and delete and duplicate cascades.
mod support;

use fagent_node_memory::{Operation, ProjectState};
use fagent_scene_input::NodeKind;
use serde_json::json;
use support::oracle::{brief, expected, same_error, state_difference, Expected};
use support::scenario::*;
use support::*;

/// `small()` with slots `body` (fill) and `foot` in master `m2`, and instance `i2`
/// filling `body` with frame `sc` holding `scc`.
fn filled() -> ProjectState {
    base(&[
        create(
            "body",
            NodeKind::Frame,
            "m2",
            json!({"slot":true,"width":"fill","height":8,"layout":{"mode":"row"}}),
        ),
        create(
            "foot",
            NodeKind::Frame,
            "m2",
            json!({"slot":true,"width":4,"height":2}),
        ),
        create(
            "sc",
            NodeKind::Frame,
            "i2",
            json!({"slotId":"body","width":"fill","height":4}),
        ),
        create(
            "scc",
            NodeKind::Rectangle,
            "sc",
            json!({"width":"50%","height":2}),
        ),
    ])
}

/// Both engines accept `ops` with the same rows.
fn accepts(state: &mut ProjectState, ops: &[Operation]) -> fagent_node_memory::Delta {
    let candidate = match expected(&state.to_snapshot(), ops) {
        Expected::Accept(candidate, _) => candidate,
        Expected::PerOp(e) | Expected::EndOfBatch(e) => panic!("reference: {}", brief(&e)),
    };
    let delta = state.apply(ops).expect("engine accepts");
    assert_eq!(state_difference(state, &candidate), None);
    assert_rebuild_matches(state);
    delta
}

#[test]
fn slot_content_is_authored_and_editable() {
    let mut state = filled();
    assert_eq!(kids(&state, "i2"), ["sc"]);
    accepts(
        &mut state,
        &[
            update("sc", json!({"height":6}), true),
            create(
                "c0",
                NodeKind::Rectangle,
                "i2",
                json!({"slotId":"foot","width":2,"height":2}),
            ),
            reorder("c0", 0),
            reparent("scc", "i2"),
            update("scc", json!({"slotId":"foot","width":2}), true),
        ],
    );
    assert_eq!(kids(&state, "i2"), ["c0", "sc", "scc"]);
    accepts(&mut state, &[delete("scc")]);
}

#[test]
fn slot_rules_fail_at_the_end_of_the_batch_in_both_engines() {
    let mut state = filled();
    let rect = |id: &str, parent: &str, props: serde_json::Value| {
        create(id, NodeKind::Rectangle, parent, props)
    };
    judge(
        &mut state,
        &[rect("x", "i2", json!({}))],
        fails("props.slotId"),
    );
    judge(
        &mut state,
        &[rect("x", "i2", json!({"slotId":"nope"}))],
        fails("props.slotId"),
    );
    judge(
        &mut state,
        &[rect("x", "f2", json!({"slotId":"body"}))],
        fails("props.slotId"),
    );
    judge(
        &mut state,
        &[rect("x", "foot", json!({}))],
        fails("props.slot"),
    );
    judge(
        &mut state,
        &[update("body", json!({"slot":null}), true)],
        fails("props.slotId"),
    );
    judge(&mut state, &[delete("body")], fails("props.slotId"));
    let outside = json!({"slot":true,"width":2,"height":2});
    judge(
        &mut state,
        &[create("x", NodeKind::Frame, "f2", outside)],
        fails("props.slot"),
    );
    // Slot content of an instance inside a master is not supported yet.
    judge(
        &mut state,
        &[
            create("in", NodeKind::Instance, "m1", json!({"componentId":"m2"})),
            rect("x", "in", json!({"slotId":"body"})),
        ],
        fails("parentId"),
    );
    // A fill child of a hugging slot fails where it is placed.
    judge(
        &mut state,
        &[update(
            "i2",
            json!({"overrides":{"body":{"width":"hug"}}}),
            true,
        )],
        fails("width"),
    );
    judge(
        &mut state,
        &[update("scc", json!({"width":3}), true)],
        ACCEPT,
    );
}

#[test]
fn the_virtual_slot_node_is_read_only_and_names_the_slot_route() {
    let mut state = filled();
    let ops = [create("x", NodeKind::Rectangle, "i2/body", json!({}))];
    let reference = match expected(&state.to_snapshot(), &ops) {
        Expected::PerOp(e) => e,
        _ => panic!("reference must reject per operation"),
    };
    let engine = state.apply(&ops).expect_err("engine rejects");
    assert!(same_error(&engine, &reference), "{}", brief(&engine));
    assert_eq!(engine.code, "INSTANCE_CHILD_READONLY");
    assert!(engine
        .message
        .contains("create_node parentId i2 with props.slotId"));
}

#[test]
fn deleting_and_duplicating_an_instance_carry_its_slot_content() {
    let mut state = filled();
    accepts(
        &mut state,
        &[Operation::CreateNote {
            id: "n1".into(),
            node_id: "scc".into(),
            text: "check".into(),
            author: None,
        }],
    );
    let delta = accepts(&mut state, &[duplicate("i2", "d-", None, None)]);
    assert_eq!(kids(&state, "d-i2"), ["d-sc"]);
    assert_eq!(kids(&state, "d-sc"), ["d-scc"]);
    let copy = state.to_snapshot();
    let copy = copy.nodes.iter().find(|n| n.id == "d-sc").unwrap();
    assert_eq!(copy.props["slotId"], "body");
    assert!(delta.nodes.upserted.contains(&"d-scc".to_owned()));
    let delta = accepts(&mut state, &[delete("i2")]);
    assert_eq!(delta.deleted_with_nodes, ["n1"]);
    for id in ["i2", "sc", "scc"] {
        assert!(delta.nodes.deleted.contains(&id.to_owned()), "{id}");
    }
}

/// Moving slot content to another slot (`slotId`) re-checks its subtree there: `gg`'s
/// percentage is definite in the fixed `s1`, not in the stretching, hugging `s2`.
#[test]
fn a_slot_id_change_rechecks_the_moved_subtree() {
    let mut state = base(&[
        update(
            "m2",
            json!({"width":20,"height":40,"layout":{"mode":"column"}}),
            true,
        ),
        create(
            "s1",
            NodeKind::Frame,
            "m2",
            json!({"slot":true,"width":8,"height":8,"layout":{"mode":"column"}}),
        ),
        create(
            "s2",
            NodeKind::Frame,
            "m2",
            json!({"slot":true,"height":8,"layout":{"mode":"column","align":"stretch"}}),
        ),
        create(
            "cc",
            NodeKind::Frame,
            "i2",
            json!({"slotId":"s1","width":"fill","height":4}),
        ),
        create(
            "gg",
            NodeKind::Rectangle,
            "cc",
            json!({"width":"50%","height":2}),
        ),
    ]);
    judge(
        &mut state,
        &[update("cc", json!({"slotId":"s2"}), true)],
        fails("width"),
    );
    judge(
        &mut state,
        &[update("gg", json!({"width":3}), true)],
        ACCEPT,
    );
    judge(
        &mut state,
        &[update("cc", json!({"slotId":"s2"}), true)],
        ACCEPT,
    );
}

/// `m2` is night-themed; the token is valid only under night. An instance placed in its
/// slot (whose expanded root drops `slotId`) takes the slot's theme too: its master's
/// virtual nodes (R2a) and its own root props (R2b) are accepted by both engines.
#[test]
fn an_instance_in_slot_content_takes_the_slot_theme() {
    let themed = || {
        base(&[
            token("op", "number", json!({"default":2,"themes":{"night":0.5}})),
            update("m2", json!({"theme":"night"}), true),
            create(
                "s1",
                NodeKind::Frame,
                "m2",
                json!({"slot":true,"width":8,"height":8}),
            ),
            create(
                "ln",
                NodeKind::Frame,
                "lib",
                json!({"theme":"night","width":50,"height":50}),
            ),
            create(
                "q",
                NodeKind::Frame,
                "ln",
                json!({"width":10,"height":10,"component":{"name":"Q"}}),
            ),
            create(
                "q1",
                NodeKind::Rectangle,
                "q",
                json!({"width":2,"height":2,"opacity":{"tokenId":"op"}}),
            ),
        ])
    };
    let r2a = json!({"componentId":"q","slotId":"s1"});
    judge(
        &mut themed(),
        &[create("y", NodeKind::Instance, "i2", r2a)],
        ACCEPT,
    );
    let r2b = json!({"componentId":"m1","slotId":"s1","opacity":{"tokenId":"op"}});
    judge(
        &mut themed(),
        &[create("y2", NodeKind::Instance, "i2", r2b)],
        ACCEPT,
    );
}
