//! Full `Candidate::validate` on a batch's final candidate: layout, override,
//! reference and link errors, and cascades that leave a valid project.
mod fixture_support;
use fagent_scene_input::{validate::Candidate, *};
use fixture_support::*;
use serde_json::json;
use std::collections::BTreeSet;

/// Applies `ops` as a batch does (cascades and link pruning) and validates the
/// final candidate in full.
fn validate(before: &Snapshot, ops: &[Operation]) -> Result<()> {
    let mut candidate = Candidate::from_snapshot(before);
    let mut changed = BTreeSet::new();
    for (index, op) in ops.iter().enumerate() {
        candidate.apply(op, &mut changed).map_err(|e| e.at(index))?;
    }
    candidate.prune_links(&mut changed);
    candidate.validate()
}

#[test]
fn layout_and_override_errors_name_the_failing_field() {
    let before = fixture(3, 20);
    let error = validate(&before, &[update("master", json!({"width":"hug"}))]).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("width"));
    let error = validate(&before, &[update("group0", json!({"width":"hug"}))]).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("width"));
    let error = validate(
        &before,
        &[update(
            "instance0",
            json!({"overrides":{"nested":{"opacity":2}}}),
        )],
    )
    .unwrap_err();
    assert_eq!(
        error.field.as_deref(),
        Some("props.overrides.nested.opacity")
    );
    validate(
        &before,
        &[update(
            "instance0",
            json!({"overrides":{"nested":{"opacity":0.5}}}),
        )],
    )
    .unwrap();
    validate(&before, &[update("label", json!({"text":"Changed"}))]).unwrap();
}

#[test]
fn missing_references_late_invalid_operations_and_links_are_rejected() {
    let before = fixture(3, 20);
    for ops in [
        vec![update("text0", json!({"fontId":"missing"}))],
        vec![update("image0", json!({"assetId":"missing"}))],
        vec![update("text0", json!({"styleId":"missing"}))],
        vec![update("text0", json!({"fontSize":{"tokenId":"missing"}}))],
        vec![
            update("group0", json!({"width":"hug"})),
            update("group1", json!({"width":"hug"})),
        ],
        vec![
            update("text0", json!({"text":"Earlier valid"})),
            update("image0", json!({"assetId":"missing"})),
        ],
        vec![update(
            "text0",
            json!({"links":[{"on":"click","action":"navigate","to":"missing"}]}),
        )],
        vec![update(
            "master",
            json!({"links":[{"on":"click","action":"navigate","to":"frame0"}]}),
        )],
        vec![
            update("group0", json!({"width":"hug"})),
            update("nested", json!({"componentId":"outer"})),
        ],
    ] {
        assert!(validate(&before, &ops).is_err(), "{ops:?}");
    }
}

#[test]
fn deleting_a_linked_frame_with_notes_prunes_links_and_cascades_notes() {
    let mut before = fixture(2, 0);
    before
        .nodes
        .iter_mut()
        .find(|n| n.id == "text1")
        .unwrap()
        .props["links"] = json!([{"on":"click","action":"navigate","to":"frame0"}]);
    before.notes.push(Note {
        id: "note".into(),
        node_id: "child0".into(),
        virtual_path: None,
        text: "Note".into(),
        author: None,
        resolved: false,
        replies: vec![],
    });
    Candidate::from_snapshot(&before).validate().unwrap();
    for op in [
        Operation::DeleteSubtree {
            id: "frame0".into(),
        },
        Operation::ReparentNode {
            id: "group0".into(),
            parent_id: "frame1".into(),
            index: None,
        },
    ] {
        validate(&before, &[op]).unwrap();
    }
}

/// Untrusted stored rows (bundle import): a link to a frame on a parent cycle fails
/// instead of walking the cycle forever.
#[test]
fn a_link_to_a_frame_on_a_parent_cycle_fails() {
    let mut before = fixture(1, 0);
    let frame = |id: &str, parent: &str| {
        node(
            id,
            NodeKind::Frame,
            Some(parent),
            json!({"width":10,"height":10}),
        )
    };
    before.nodes.push(frame("loop_a", "loop_b"));
    before.nodes.push(frame("loop_b", "loop_a"));
    let page = before
        .nodes
        .iter()
        .find(|n| n.kind == NodeKind::Page)
        .unwrap()
        .id
        .clone();
    before.nodes.push(node(
        "linker",
        NodeKind::Frame,
        Some(&page),
        json!({"width":10,"height":10,"links":[{"on":"click","action":"navigate","to":"loop_a"}]}),
    ));
    assert!(Candidate::from_snapshot(&before).validate().is_err());
}

/// The override-target suggestion lists the master's descendants, nested included.
#[test]
fn a_mistyped_override_target_suggests_a_master_descendant() {
    let mut before = fixture(1, 0);
    let size = json!({"width":10,"height":10});
    before.nodes.push(node(
        "outer_box",
        NodeKind::Frame,
        Some("outer"),
        size.clone(),
    ));
    before
        .nodes
        .push(node("outer_deep", NodeKind::Frame, Some("outer_box"), size));
    validate(&before, &[]).unwrap();
    let ops = [update(
        "instance0",
        json!({"overrides":{"outer_deeep":{"visible":false}}}),
    )];
    let error = validate(&before, &ops).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("props.overrides.outer_deeep"));
    let suggestion = error.node.as_ref().and_then(|n| n.suggestion.as_deref());
    assert_eq!(suggestion, Some("outer_deep"), "{error:?}");
}

/// Copies of a page, a frame and the master pass full validation; a copied page keeps
/// its outside links, and a frame copied onto another page keeps its instances valid.
#[test]
fn duplicated_pages_frames_and_masters_validate() {
    let mut before = fixture(2, 5);
    before
        .nodes
        .iter_mut()
        .find(|n| n.id == "text1")
        .unwrap()
        .props["links"] = json!([{"on":"click","action":"navigate","to":"frame0"}]);
    let dup = |id: &str, prefix: &str, parent: Option<&str>| Operation::DuplicateSubtree {
        id: id.into(),
        prefix: prefix.into(),
        parent_id: parent.map(Into::into),
        index: None,
    };
    validate(&before, &[dup("page1", "c-", None)]).unwrap();
    validate(&before, &[dup("frame0", "c-", Some("page1"))]).unwrap();
    validate(&before, &[dup("master", "c-", None)]).unwrap();
    let all = [dup("page0", "a-", None), dup("page0", "b-", None)];
    validate(&before, &all).unwrap();
}

/// Applies `ops` like [`validate`] and returns the validated candidate.
fn commit(before: &Snapshot, ops: &[Operation]) -> Result<Candidate> {
    let mut candidate = Candidate::from_snapshot(before);
    let mut changed = BTreeSet::new();
    for (index, op) in ops.iter().enumerate() {
        candidate.apply(op, &mut changed).map_err(|e| e.at(index))?;
    }
    candidate.prune_links(&mut changed);
    candidate.validate()?;
    Ok(candidate)
}

fn create_note(id: &str, node: &str) -> Operation {
    Operation::CreateNote {
        id: id.into(),
        node_id: node.into(),
        text: "Keep this".into(),
        author: None,
    }
}

fn re_anchor(id: &str, node: &str) -> Operation {
    Operation::UpdateNote {
        id: id.into(),
        text: None,
        resolved: None,
        node_id: Some(node.into()),
    }
}

/// The note as stored: (nodeId, virtualPath).
fn anchor_of(candidate: &Candidate, id: &str) -> (String, Option<String>) {
    let note = &candidate.notes[id];
    (note.node_id.clone(), note.virtual_path.clone())
}

fn anchor(node: &str, path: Option<&str>) -> (String, Option<String>) {
    (node.into(), path.map(str::to_owned))
}

// `instance0` uses `outer`, whose `nested` instance uses `master` (child `label`).
#[test]
fn virtual_note_anchors_to_instance() {
    let before = fixture(1, 0);
    let after = commit(
        &before,
        &[
            create_note("n1", "instance0/nested"),
            create_note("n2", "instance0/nested/label"),
        ],
    )
    .unwrap();
    assert_eq!(anchor_of(&after, "n1"), anchor("instance0", Some("nested")));
    assert_eq!(
        anchor_of(&after, "n2"),
        anchor("instance0", Some("nested/label"))
    );
    let json = serde_json::to_value(&after.notes["n2"]).unwrap();
    assert_eq!(
        json,
        json!({"id":"n2","nodeId":"instance0","virtualPath":"nested/label","text":"Keep this"})
    );
}

#[test]
fn update_note_virtual_reanchor_and_clear() {
    let before = fixture(1, 0);
    let create = create_note("n1", "text0");
    let after = commit(
        &before,
        &[create.clone(), re_anchor("n1", "instance0/nested")],
    )
    .unwrap();
    assert_eq!(anchor_of(&after, "n1"), anchor("instance0", Some("nested")));
    let text_only = Operation::UpdateNote {
        id: "n1".into(),
        text: Some("Changed".into()),
        resolved: None,
        node_id: None,
    };
    let ops = [
        create.clone(),
        re_anchor("n1", "instance0/nested"),
        text_only,
    ];
    let after = commit(&before, &ops).unwrap();
    assert_eq!(anchor_of(&after, "n1"), anchor("instance0", Some("nested")));
    let ops = [
        create,
        re_anchor("n1", "instance0/nested"),
        re_anchor("n1", "instance0"),
    ];
    let after = commit(&before, &ops).unwrap();
    assert_eq!(anchor_of(&after, "n1"), anchor("instance0", None));
}

#[test]
fn virtual_note_anchor_errors() {
    let before = fixture(1, 0);
    for node in [
        "missing/label",          // unknown instance
        "frame0/text0",           // first segment is not an instance
        "instance0/label",        // not a descendant of `outer`
        "instance0/outer",        // the master root itself
        "instance0/nested/other", // unknown segment in the nested master
        "instance0/text0/label",  // not in the master
        "nested/label/more",      // `label` is not an instance
        "instance0/",
    ] {
        let error = commit(&before, &[create_note("n1", node)]).err().unwrap();
        assert_eq!(error.code, "VALIDATION_FAILED", "{node}");
        assert_eq!(error.field.as_deref(), Some("nodeId"), "{node}");
        assert_eq!(error.op_index, Some(0), "{node}");
        assert_eq!(
            error.message, "Virtual node does not exist in its instance",
            "{node}"
        );
        let ops = [create_note("n1", "text0"), re_anchor("n1", node)];
        let error = commit(&before, &ops).err().unwrap();
        assert_eq!(
            (error.field.as_deref(), error.op_index),
            (Some("nodeId"), Some(1))
        );
    }
}

#[test]
fn stale_virtual_path_survives_master_edit() {
    let before = fixture(1, 0);
    let after = commit(&before, &[create_note("n1", "instance0/nested")]).unwrap();
    let mut stored = before.clone();
    stored.notes = after.notes.values().cloned().collect();
    // Deleting the master child (and repointing the instance) leaves the path dangling.
    for edit in [
        Operation::DeleteSubtree {
            id: "nested".into(),
        },
        update("instance0", json!({"componentId":"master","width":"fill"})),
    ] {
        let reply = Operation::ReplyNote {
            id: "n1".into(),
            text: "Still here".into(),
            author: None,
        };
        let after = commit(&stored, &[edit.clone(), reply]).unwrap();
        assert_eq!(
            anchor_of(&after, "n1"),
            anchor("instance0", Some("nested")),
            "{edit:?}"
        );
    }
}

#[test]
fn instance_delete_cascades_virtual_note() {
    let before = fixture(1, 0);
    let ops = [
        create_note("n1", "instance0/nested/label"),
        Operation::DeleteSubtree {
            id: "frame0".into(),
        },
    ];
    let after = commit(&before, &ops).unwrap();
    assert!(after.notes.is_empty());
    assert_eq!(after.deleted_note_ids(), vec!["n1".to_owned()]);
}

#[test]
fn stored_virtual_path_shape_checked() {
    let before = fixture(1, 0);
    let stored = |node: &str, path: &str| {
        let mut snapshot = before.clone();
        snapshot.notes.push(Note {
            id: "n1".into(),
            node_id: node.into(),
            virtual_path: Some(path.into()),
            text: "Keep".into(),
            author: None,
            resolved: false,
            replies: vec![],
        });
        Candidate::from_snapshot(&snapshot).validate()
    };
    stored("instance0", "nested/label").unwrap();
    // Shape only: a dangling path still loads.
    stored("instance0", "gone").unwrap();
    let nine = ["a"; 9].join("/");
    for (node, path) in [
        ("instance0", ""),
        ("instance0", "nested//label"),
        ("instance0", "bad id"),
        ("instance0", nine.as_str()),
        ("text0", "label"),
    ] {
        let error = stored(node, path).unwrap_err();
        assert_eq!(error.field.as_deref(), Some("virtualPath"), "{node} {path}");
    }
}

/// A root frame's size is refused where the checks of every node reach it, or else at the
/// end: a root's own words change the message, never which mistake is told first.
#[test]
fn a_root_frame_size_is_told_in_its_own_words_and_in_its_turn() {
    let numeric = "Root frames require a numeric width";
    let hug = "Root frames require a numeric height or \"hug\"";
    let grid = "Only row, column and free layout are supported";
    let cases = [
        (json!({"width":"fill","height":100}), "width", numeric),
        (json!({"width":"50%","height":"fill"}), "width", numeric),
        (json!({"width":"375px","opacity":2}), "width", numeric),
        (json!({"width":"hug","height":100}), "width", numeric),
        (json!({"width":100,"height":"fill"}), "height", hug),
        (json!({"width":"hug","height":"tall"}), "height", hug),
        // The size word `hug` passes the shared checks, so any other mistake comes first.
        (
            json!({"width":"hug","height":100,"layout":{"mode":"grid"}}),
            "layout.mode",
            grid,
        ),
        (
            json!({"width":"hug","height":100,"opacity":2}),
            "opacity",
            "Expected a finite number",
        ),
        (
            json!({"width":"hug","layout":{"mode":"row","wrap":true}}),
            "width",
            numeric,
        ),
        // An error that is not about a size word keeps its message.
        (
            json!({"width":0,"height":100,"layout":{"mode":"row","wrap":true}}),
            "width",
            "Wrap requires definite positive width",
        ),
        (
            json!({"width":100,"height":"hug","layout":{"mode":"free"}}),
            "height",
            "Root height hug requires a row or column layout",
        ),
    ];
    let before = fixture(3, 20);
    for (props, field, message) in cases {
        let create = Operation::CreateNode {
            id: "new".into(),
            kind: NodeKind::Frame,
            parent_id: Some("page0".into()),
            props: props.clone(),
            index: None,
        };
        let error = validate(&before, &[create]).expect_err(&props.to_string());
        assert_eq!(error.code, "VALIDATION_FAILED", "{props}");
        assert_eq!(error.field.as_deref(), Some(field), "{props}: {error}");
        assert!(error.message.starts_with(message), "{props}: {error}");
    }
}
