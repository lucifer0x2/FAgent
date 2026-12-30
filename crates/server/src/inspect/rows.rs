//! The row form of a scene: each value once, under columns declared once. It says the same as
//! the object form; the tests rebuild one from the other.
//!
//! Numbers are rounded to [`GRID`] px. The layout puts boxes on a 1/64 px (0.0156) grid, so a
//! rounded value still names one grid position, and an edge added up from two values is off by
//! at most 0.001 px: a comparison of two edges can neither hide nor invent one grid step, let
//! alone a pixel. Diagnostics are computed from the exact values before this.
use super::path_of_lines;
use serde_json::{json, Value};
use std::collections::HashSet;

/// Steps per pixel: numbers are exact to 0.001 px.
const GRID: f64 = 1000.0;
const BOUNDS: [&str; 4] = ["x", "y", "width", "height"];
/// `x` and `y` (the baseline) are relative to the node, the measured glyph extent `ink…` to
/// `x` and `y`, as in the object form's `inkBounds`.
pub(super) const LINE: [&str; 8] = [
    "text",
    "x",
    "y",
    "width",
    "inkX",
    "inkY",
    "inkWidth",
    "inkHeight",
];

/// The declared columns for the requested `fields`.
pub(super) fn columns(fields: &[&str]) -> Vec<&'static str> {
    let mut columns = vec!["id"];
    if fields.contains(&"bounds") {
        columns.extend(BOUNDS);
    }
    if fields.contains(&"lines") {
        columns.push("lines");
    }
    columns.push("extra");
    columns
}

/// One scene node. `extra` holds `hidden:true`, an `effectiveTheme` other than the frame's
/// (`theme`) and the `textPath` of its `lines`; it and an empty `lines` before nothing are left out.
pub(super) fn node(node: &Value, fields: &[&str], theme: &Value) -> Value {
    let mut row = vec![node["id"].clone()];
    if fields.contains(&"bounds") {
        row.extend(BOUNDS.map(|side| number(&node["bounds"][side])));
    }
    let mut extra = json!({});
    if node["hidden"] == true {
        extra["hidden"] = json!(true);
    }
    if node["effectiveTheme"] != *theme {
        extra["effectiveTheme"] = node["effectiveTheme"].clone();
    }
    if let Some(mut path) = path_of_lines(node).filter(|_| fields.contains(&"lines")) {
        round(&mut path);
        extra["textPath"] = path;
    }
    let extra = Some(extra).filter(|e| e != &json!({}));
    if fields.contains(&"lines") {
        let lines: Vec<_> = node["lines"]
            .as_array()
            .into_iter()
            .flatten()
            .map(line)
            .collect();
        if !lines.is_empty() || extra.is_some() {
            row.push(Value::Array(lines));
        }
    }
    row.extend(extra);
    Value::Array(row)
}

fn line(line: &Value) -> Value {
    let mut row = vec![line["text"].clone()];
    row.extend(["x", "y", "width"].map(|key| number(&line[key])));
    if let Some(ink) = line.get("inkBounds").filter(|ink| !ink.is_null()) {
        row.extend(BOUNDS.map(|side| number(&ink[side])));
    }
    Value::Array(row)
}

/// Rounds a number to [`GRID`] and drops `.0`; any other value stays as it is.
fn number(value: &Value) -> Value {
    // No layout reaches 1e12 px; past it the product would lose digits, not round them.
    let Some(n) = value.as_f64().filter(|n| n.abs() < 1e12) else {
        return value.clone();
    };
    let rounded = (n * GRID).round() / GRID;
    if rounded.fract() == 0.0 {
        return json!(rounded as i64);
    }
    json!(rounded)
}

/// Diagnostics of a response that states the scene once: overflow items lose the key and scope
/// every one repeats, the summary its copy of the provenance, and a message stays on the first
/// item it applies to.
pub(super) fn diagnostics(list: &mut [Value]) {
    let mut told: HashSet<String> = HashSet::new();
    for issue in list
        .iter_mut()
        .filter(|d| crate::text_diagnostics::is_overflow(d))
    {
        let fields = issue.as_object_mut().expect("an overflow item");
        for repeated in ["sourceSceneKey", "provenance", "scope"] {
            fields.remove(repeated);
        }
        let message = fields.get("message").and_then(Value::as_str);
        if message.is_some_and(|m| !told.insert(m.to_owned())) {
            fields.remove("message");
        }
        round(issue);
    }
}

fn round(value: &mut Value) {
    match value {
        Value::Number(_) => *value = number(value),
        Value::Array(items) => items.iter_mut().for_each(round),
        Value::Object(fields) => fields.values_mut().for_each(round),
        _ => {}
    }
}

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;
