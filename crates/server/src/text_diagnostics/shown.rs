//! The warnings a preview carries: what is wrong with the pictures it shows, small enough to
//! read next to them. A scene covers its whole frame, so its diagnostics are first narrowed to
//! the visible nodes in the picture, then counted, and only then cut to the first few.
use super::budget::{is_item, is_warning, SUMMARY};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// Warnings one preview lists; its `total` counts them all.
const LISTED: usize = 5;
/// Layout diagnostics that are text, `CODE node=<id> …`: a glyph or an ellipsis that does not
/// look as authored.
const GLYPHS: [&str; 3] = [
    "MISSING_GLYPH",
    "GLYPH_CHECK_UNAVAILABLE",
    "TEXT_ELLIPSIS_UNAVAILABLE",
];
/// The layout stops listing glyph diagnostics at some point and says so with this code.
const GLYPHS_CUT: &str = "GLYPH_DIAGNOSTICS_LIMIT";
/// Overhang of an edge that is no rounding or bearing, as in the overflow check itself.
const TOLERANCE: f64 = 0.5;

/// The warnings of one picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Warnings {
    /// Code and node of every warning, in scene order.
    found: Vec<(String, String)>,
    /// The first [`LISTED`] in full.
    items: Vec<Value>,
    /// The scene had cut its own list, so there may be more.
    cut: bool,
}

/// Warnings about the visible nodes of `root`'s subtree in the computed scene of its frame.
pub(crate) fn warnings(scene: &Value, root: &str) -> Warnings {
    let visible = visible(scene, root);
    let mut out = Warnings::default();
    let list = scene["diagnostics"].as_array();
    for issue in list.into_iter().flatten() {
        let item = match issue.as_str() {
            Some(text) if text.starts_with(GLYPHS_CUT) => {
                out.cut = true;
                continue;
            }
            Some(text) => glyph(text),
            // The scene stores warnings before info, so it cut a warning only if it kept
            // nothing else.
            None if issue["code"] == SUMMARY => {
                let mut items = list.into_iter().flatten().filter(|d| is_item(d));
                out.cut |= issue["omittedNodes"].as_u64() > Some(0) && items.all(is_warning);
                continue;
            }
            None => Some(issue).filter(|d| is_warning(d)).map(overflow),
        };
        let Some(item) = item else { continue };
        let node = item["nodeId"].as_str().unwrap_or_default();
        if !visible.contains(node) {
            continue;
        }
        let code = item["code"].as_str().unwrap_or_default().to_owned();
        out.found.push((code, node.to_owned()));
        if out.items.len() < LISTED {
            out.items.push(item);
        }
    }
    out
}

/// The `warnings` field for the pictures shown, each with its warnings, or `None` where they
/// are not known. Pictures take turns, so one bad screen does not hide the others; a node
/// shown twice counts once.
pub(crate) fn report(pictures: Vec<(&str, Option<&Warnings>)>) -> Value {
    let unknown: Vec<&str> = pictures
        .iter()
        .filter(|(_, warnings)| warnings.is_none())
        .map(|(id, _)| *id)
        .collect();
    let checked: Vec<&Warnings> = pictures.into_iter().filter_map(|(_, w)| w).collect();
    let mut out = Map::new();
    if !checked.is_empty() {
        let found: HashSet<_> = checked.iter().flat_map(|w| &w.found).collect();
        let mut told = HashSet::new();
        let turns =
            (0..LISTED).flat_map(|turn| checked.iter().filter_map(move |w| w.items.get(turn)));
        let items: Vec<&Value> = turns
            .filter(|item| told.insert((item["code"].as_str(), item["nodeId"].as_str())))
            .take(LISTED)
            .collect();
        out.insert("total".into(), json!(found.len()));
        out.insert("items".into(), json!(items));
        if checked.iter().any(|w| w.cut) {
            out.insert("atLeast".into(), json!(true));
        }
    }
    if !unknown.is_empty() {
        out.insert("notChecked".into(), json!(unknown));
    }
    Value::Object(out)
}

/// `root` and its descendants that paint: not `visible:false`, not faded out by `opacity:0`.
fn visible<'a>(scene: &'a Value, root: &str) -> HashSet<&'a str> {
    let mut visible = HashSet::new();
    // Scene nodes are in paint order, parents before children.
    for node in scene["nodes"].as_array().into_iter().flatten() {
        let Some(id) = node["id"].as_str() else {
            continue;
        };
        let inside = id == root
            || node["parentId"]
                .as_str()
                .is_some_and(|parent| visible.contains(parent));
        if inside && node["hidden"] != true && node["opacity"].as_f64() != Some(0.0) {
            visible.insert(id);
        }
    }
    visible
}

/// A layout diagnostic `CODE node=<id> <message>` as an object; `None` for any other text.
fn glyph(text: &str) -> Option<Value> {
    let (code, rest) = text.split_once(" node=")?;
    let end = rest.find([' ', ':'])?;
    let message = rest[end..].trim_start_matches([' ', ':']);
    GLYPHS
        .contains(&code)
        .then(|| json!({"code":code,"severity":"warning","nodeId":&rest[..end],"message":message}))
}

/// An overflow item in short: how far text passes its box on each side, taken from its
/// examples, and which nodes clip it. `inspect_layout` has the lines behind it.
fn overflow(issue: &Value) -> Value {
    let mut item = json!({"code":issue["code"],"severity":issue["severity"],"nodeId":issue["nodeId"],"outsideLineCount":issue["outsideLineCount"]});
    let mut past: Map<String, Value> = Map::new();
    let mut clips: Vec<&Value> = Vec::new();
    for example in issue["examples"].as_array().into_iter().flatten() {
        for (side, by) in overhang(&issue["box"], example) {
            let known = past.get(side).and_then(Value::as_f64).unwrap_or(TOLERANCE);
            if by > known {
                past.insert(side.into(), json!((by * 100.0).round() / 100.0));
            }
        }
        for id in example["clipNodeIds"].as_array().into_iter().flatten() {
            if !clips.contains(&id) {
                clips.push(id);
            }
        }
    }
    if !past.is_empty() {
        item["outsideBy"] = Value::Object(past);
    }
    if !clips.is_empty() {
        item["clipNodeIds"] = json!(clips);
    }
    item
}

/// Pixels by which a line's advance or ink passes each side of `own`, negative inside.
fn overhang(own: &Value, line: &Value) -> [(&'static str, f64); 4] {
    let edge = |rect: &Value, at: &str, length: &str| {
        let start = rect[at].as_f64()?;
        Some((start, start + rect[length].as_f64()?))
    };
    let passes = |at: &str, length: &str, rects: &[&Value]| {
        let (low, high) = edge(own, at, length).unwrap_or_default();
        rects
            .iter()
            .filter_map(|rect| edge(rect, at, length))
            .fold((f64::MIN, f64::MIN), |(before, after), (start, end)| {
                (before.max(low - start), after.max(end - high))
            })
    };
    let (advance, ink) = (&line["advance"], &line["ink"]);
    let (left, right) = passes("x", "width", &[advance, ink]);
    let (top, bottom) = passes("y", "height", &[ink]);
    [
        ("left", left),
        ("right", right),
        ("top", top),
        ("bottom", bottom),
    ]
}

#[cfg(test)]
#[path = "shown_tests.rs"]
mod tests;
