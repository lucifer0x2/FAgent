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
