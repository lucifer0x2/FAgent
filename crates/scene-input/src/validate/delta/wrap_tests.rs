//! A wrapping `layout.breakpoints` rule needs a definite width only where it applies
//! (Task 58): each interval is checked with its own `responsive` entries applied, so a
//! hugging base with a width entry at the wrapping widths is valid. Batches that pass
//! the per-operation checks are judged by full validation and the delta rules alike.
use super::slots_tests::{apply, judge, snapshot};
use crate::validate::Candidate;
use crate::{Operation, Result};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// A hugging column that wraps as a row at viewport widths up to `wraps_up_to`.
fn wrapping(wraps_up_to: u32, responsive: Option<Value>) -> Value {
    let mut props = json!({"width":"hug","layout":{"mode":"column","breakpoints":[
        {"maxWidth":wraps_up_to,"layout":{"mode":"row","wrap":true}}]}});
    if let Some(list) = responsive {
        props["responsive"] = list;
    }
    json!({"op":"create_node","id":"w","kind":"frame","parentId":"f","props":props})
}

fn width_up_to(max: u32) -> Option<Value> {
    Some(json!([{"maxWidth":max,"props":{"width":500}}]))
}

/// The per-operation checks of `ops` on `before`.
fn per_op(before: &Candidate, ops: &[Value]) -> Result<()> {
    let mut probe = before.clone();
    let mut changed = BTreeSet::new();
    for op in ops {
        let op: Operation = serde_json::from_value(op.clone()).unwrap();
        probe.apply(&op, &mut changed)?;
    }
    Ok(())
}

/// Whether the batch is accepted: per operation, then end of batch (full = delta).
fn accepted(before: &Candidate, ops: &[Value]) -> bool {
    per_op(before, ops).is_ok() && judge(before, ops)
}

#[test]
fn a_wrapping_alternate_is_checked_with_its_own_interval_entries() {
    let base = Candidate::from_snapshot(&snapshot(vec![]));
    base.validate().unwrap();
    // Definite where the row wraps; the hugging column applies above 600 only.
    assert!(accepted(&base, &[wrapping(600, width_up_to(600))]));
    // No width entry: the wrapping row has no definite width.
    assert!(!accepted(&base, &[wrapping(600, None)]));
    // The row wraps up to 800, the width entry stops at 600: (600, 800] hugs.
    let error = per_op(&base, &[wrapping(800, width_up_to(600))]).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("width"));
    assert!(
        error.message.ends_with("at viewport widths up to 800"),
        "{error:?}"
    );
    // A base wrap still needs a definite base width.
    let base_wrap = json!({"op":"create_node","id":"w","kind":"frame","parentId":"f",
        "props":{"width":"hug","layout":{"mode":"row","wrap":true}}});
    assert!(!accepted(&base, &[base_wrap]));
}

#[test]
fn dropping_the_width_entry_of_a_stored_wrapping_node_is_rejected() {
    let (created, ..) = apply(
        &Candidate::from_snapshot(&snapshot(vec![])),
        &[wrapping(600, width_up_to(600))],
    );
    let stored = serde_json::to_value(&created.nodes["w"]).unwrap();
    let before = Candidate::from_snapshot(&snapshot(vec![stored]));
    before.validate().unwrap();
    let drop = json!({"op":"update_node","id":"w","props":{"responsive":null},"merge":true});
    assert!(!accepted(&before, &[drop]));
    let narrower = json!({"op":"update_node","id":"w","merge":true,
        "props":{"responsive":[{"maxWidth":600,"props":{"width":320}}]}});
    assert!(accepted(&before, &[narrower]));
    // Moving the wrap above the width entry exposes a hugging interval.
    let wider = json!({"op":"update_node","id":"w","merge":true,"props":{"layout":{
        "mode":"column","breakpoints":[{"maxWidth":900,"layout":{"mode":"row","wrap":true}}]}}});
    assert!(!accepted(&before, &[wider]));
}

/// A 400 px column parent `w` that wraps as a row at viewport widths up to 600 (`None`)
/// or whose base row wraps (`Some`), and its `width:"fill"` child `c`.
fn parent_and_fill_child(base_wraps: bool, child: Value) -> Vec<Value> {
    let layout = match base_wraps {
        true => json!({"mode":"row","wrap":true}),
        false => json!({"mode":"column","breakpoints":[
            {"maxWidth":600,"layout":{"mode":"row","wrap":true}}]}),
    };
    let mut props = json!({"width":"fill","height":10});
    props
        .as_object_mut()
        .unwrap()
        .extend(child.as_object().unwrap().clone());
    vec![
        json!({"op":"create_node","id":"w","kind":"frame","parentId":"f",
            "props":{"width":400,"layout":layout}}),
        json!({"op":"create_node","id":"c","kind":"frame","parentId":"w","props":props}),
    ]
}

#[test]
fn a_fill_child_needs_min_width_only_where_its_parent_wraps() {
    let base = Candidate::from_snapshot(&snapshot(vec![]));
    let narrow_min = json!({"responsive":[{"maxWidth":600,"props":{"minWidth":120}}]});
    // The parent wraps only up to 600: no minWidth there is rejected for that interval.
    let ops = parent_and_fill_child(false, json!({}));
    let error = per_op(&base, &ops).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("minWidth"));
    assert!(
        error.message.ends_with("at viewport widths up to 600"),
        "{error:?}"
    );
    assert!(!accepted(&base, &ops));
    // A minWidth entry up to 600 covers every width where the parent wraps.
    assert!(accepted(
        &base,
        &parent_and_fill_child(false, narrow_min.clone())
    ));
    // A wrapping base still needs a positive minWidth at every width.
    let error = per_op(&base, &parent_and_fill_child(true, json!({}))).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("minWidth"));
    assert!(!error.message.contains("viewport widths"), "{error:?}");
    assert!(!accepted(&base, &parent_and_fill_child(true, narrow_min)));
    assert!(accepted(
        &base,
        &parent_and_fill_child(true, json!({"minWidth":120}))
    ));
}

/// Delta parity: a parent layout change rechecks its children (`layout` descends).
#[test]
fn a_parent_that_starts_wrapping_at_every_width_rechecks_its_fill_child() {
    let narrow_min = json!({"responsive":[{"maxWidth":600,"props":{"minWidth":120}}]});
    let (created, ..) = apply(
        &Candidate::from_snapshot(&snapshot(vec![])),
        &parent_and_fill_child(false, narrow_min),
    );
    let stored = ["w", "c"].map(|id| serde_json::to_value(&created.nodes[id]).unwrap());
    let before = Candidate::from_snapshot(&snapshot(stored.to_vec()));
    before.validate().unwrap();
    let wrap_always = json!({"op":"update_node","id":"w","merge":true,
        "props":{"layout":{"mode":"row","wrap":true,"breakpoints":null}}});
    assert!(!accepted(&before, &[wrap_always]));
    let wrap_wider = json!({"op":"update_node","id":"w","merge":true,"props":{"layout":{
        "breakpoints":[{"maxWidth":900,"layout":{"mode":"row","wrap":true}}]}}});
    assert!(!accepted(&before, &[wrap_wider]));
    let wrap_narrower = json!({"op":"update_node","id":"w","merge":true,"props":{"layout":{
        "breakpoints":[{"maxWidth":400,"layout":{"mode":"row","wrap":true}}]}}});
    assert!(accepted(&before, &[wrap_narrower]));
}
