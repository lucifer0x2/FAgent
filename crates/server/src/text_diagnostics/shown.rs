//! The warnings a preview carries: what is wrong with the pictures it shows, small enough to
//! read next to them. A scene covers its whole frame, so its text is measured again as the
//! picture shows it, its other diagnostics are narrowed to the visible nodes in the picture, and
//! only what is left is counted and cut to the first few.
use super::{budget::is_warning, overflow::of_picture};
use crate::vector_diagnostics::{
    not_drawn, not_measured, properties_not_drawn, shown, NOT_DRAWN, NOT_MEASURED,
};
use fagent_layout::{lacks_feature, missing_feature, FONT_FEATURE_MISSING};
use fagent_scene_input::scene_diagnostics::{
    effects_not_shown, CANVAS_NOT_DRAWN, EFFECT_LIMIT, PATTERN_EMPTY,
};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};

/// Warnings one preview lists; its `total` counts them all.
const LISTED: usize = 5;
/// Diagnostics that are text, `CODE node=<id> …`: a glyph, an ellipsis, a font, a vector or a property
/// that does not look as authored.
const NAMED: [&str; 10] = [
    "MISSING_GLYPH",
    "GLYPH_CHECK_UNAVAILABLE",
    "TEXT_ELLIPSIS_UNAVAILABLE",
    NOT_MEASURED,
    "FONT_AXIS_MISSING",
    FONT_FEATURE_MISSING,
    "TEXT_PATH_TOO_SHORT",
    "VECTOR_OUTSIDE_VIEW_BOX",
    NOT_DRAWN,
    CANVAS_NOT_DRAWN,
];
/// Of those, what a picture lacks: it cannot be seen in it, so it is listed before anything else is
/// left out.
const LACKS: [&str; 4] = [NOT_DRAWN, CANVAS_NOT_DRAWN, EFFECT_LIMIT, PATTERN_EMPTY];
/// Of those, what changes nothing in a picture: it is the first to be left out.
const HARMLESS: &str = FONT_FEATURE_MISSING;
/// The layout stops listing its diagnostics at some point and says so with this code.
const GLYPHS_CUT: &str = "GLYPH_DIAGNOSTICS_LIMIT";
/// Overhang of an edge that is no rounding or bearing, as in the overflow check itself.
const TOLERANCE: f64 = 0.5;

/// The warnings of one picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Warnings {
    /// Code and node of every warning, and the property it is about where that is said.
    found: Vec<[String; 3]>,
    /// The first [`LISTED`] in full; what the picture [`LACKS`] is always among them.
    items: Vec<Value>,
    /// The scene had cut its list of glyph diagnostics, so there may be more.
    cut: bool,
}

/// Warnings about the picture of `root`, a node in the computed `scene` of its frame, which is
/// drawn without its ancestors. `intentional` names the text that is meant to overflow, and `typed`
/// the texts that were not measured as they ask ([`crate::vector_diagnostics::typed_texts`]).
pub(crate) fn warnings(
    scene: &Value,
    root: &str,
    intentional: &[String],
    typed: &Value,
) -> Warnings {
    let visible = shown(scene, root);
    let mut out = Warnings::default();
    let texts = scene["diagnostics"].as_array().into_iter().flatten();
    let mut texts: Vec<&str> = texts.filter_map(Value::as_str).collect();
    out.cut = texts.iter().any(|text| text.starts_with(GLYPHS_CUT));
    // The scene's names the first vector of the whole frame, which may be in another picture.
    let undrawn = texts.iter().any(|text| text.starts_with(NOT_DRAWN));
    let undrawn = undrawn.then(|| not_drawn(scene, root)).flatten();
    let mut undrawn: Vec<_> = undrawn.into_iter().map(|line| (None, line)).collect();
    // So does the scene's list of a property, which only a Chromium server adds.
    let all = scene["diagnostics"].as_array().into_iter().flatten();
    if all.into_iter().any(|item| item["code"] == CANVAS_NOT_DRAWN) {
        let properties = properties_not_drawn(scene, root).into_iter();
        undrawn.extend(properties.map(|(property, line)| (Some(property), line)));
    }
    let notes = texts.iter().filter(|text| text.starts_with(HARMLESS));
    let harmless = missing_features(scene, &visible, &Vec::from_iter(notes.copied()));
    let whole = [NOT_DRAWN, NOT_MEASURED, HARMLESS];
    texts.retain(|text| !whole.iter().any(|code| text.starts_with(code)));
    let unset = not_measured(scene, root, typed);
    let undrawn = undrawn.iter().filter_map(|(property, line)| {
        let mut item = named_item(line)?;
        if let Some(property) = property {
            item["property"] = json!(property);
        }
        Some(item)
    });
    // And so do its effects and patterns, which a picture with fewer nodes may have.
    let mut all = scene["diagnostics"].as_array().into_iter().flatten();
    let some = all.any(|item| item["code"] == EFFECT_LIMIT || item["code"] == PATTERN_EMPTY);
    let effects = some.then(|| effects_not_shown(scene, &|id| visible.contains(id)));
    let effects = effects.into_iter().flatten().map(|item| {
        json!({"code":item["code"],"severity":"warning","nodeId":item["nodeIds"][0],
            "count":item["count"],"message":item["message"]})
    });
    let named = unset.as_deref().into_iter().chain(texts);
    let named = named.filter_map(named_item).chain(undrawn).chain(effects);
    let measured = of_picture(scene, root, intentional);
    let measured = measured.iter().filter(|issue| is_warning(issue));
    for item in named.chain(measured.map(overflow)).chain(harmless) {
        if !visible.contains(item["nodeId"].as_str().unwrap_or_default()) {
            continue;
        }
        out.found.push(about(&item).map(str::to_owned));
        out.items.push(item);
    }
    shorten(&mut out.items, |item| item);
    out
}

/// The scene's `notes` about features that a font lacks, for the texts of a picture: one of the whole
/// frame may name others.
fn missing_features(scene: &Value, visible: &HashSet<&str>, notes: &[&str]) -> Vec<Value> {
    if notes.is_empty() {
        return Vec::new();
    }
    let mut asked: BTreeMap<(&str, &str), Vec<&str>> = BTreeMap::new();
    for node in scene["nodes"].as_array().into_iter().flatten() {
        let (Some(id), Some(font)) = (node["id"].as_str(), node["fontId"].as_str()) else {
            continue;
        };
        let features = node["fontFeatures"].as_object().into_iter().flatten();
        for (feature, _) in features.filter(|(_, v)| **v != 0 && visible.contains(id)) {
            asked.entry((font, feature)).or_default().push(id);
        }
    }
    let lacking = asked.into_iter().filter_map(|((font, feature), texts)| {
        let lacks = lacks_feature(font, feature);
        notes.iter().find(|note| note.contains(&lacks))?;
        let mut item = named_item(&missing_feature(font, feature, &texts))?;
        item["property"] = json!(format!("fontFeatures.{feature}"));
        Some(item)
    });
    lacking.collect()
}

/// What a warning is about: its code, node and property. Two that agree in it are one.
fn about(item: &Value) -> [&str; 3] {
    ["code", "nodeId", "property"].map(|key| item[key].as_str().unwrap_or_default())
}

/// Cuts `items` to the first [`LISTED`], with what is [`HARMLESS`] behind the others. One that says
/// what a picture [`LACKS`] takes the place of the last one that does not.
fn shorten<T>(items: &mut Vec<T>, value: impl Fn(&T) -> &Value) {
    items.sort_by_key(|item| value(item)["code"] == HARMLESS);
    let lacks = |item: &T| LACKS.iter().any(|code| value(item)["code"] == *code);
    for at in LISTED..items.len() {
        if lacks(&items[at]) {
            if let Some(last) = items[..LISTED].iter().rposition(|item| !lacks(item)) {
                items.swap(at, last);
            }
        }
    }
    items.truncate(LISTED);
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
        let mut items: Vec<&Value> = turns.filter(|item| told.insert(about(item))).collect();
        shorten(&mut items, |item| *item);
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

/// A layout diagnostic `CODE node=<id> <message>` as an object; `None` for any other text.
fn named_item(text: &str) -> Option<Value> {
    let (code, rest) = text.split_once(" node=")?;
    let end = rest.find([' ', ':'])?;
    let message = rest[end..].trim_start_matches([' ', ':']);
    NAMED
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
