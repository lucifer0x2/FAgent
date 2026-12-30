//! The properties only a `vector` takes, `path`, `viewBox` and `fillRule`, and its paint, which
//! differs from that of a box: `"none"` is a fill, a stroke runs along the path and has no sides,
//! and entries of `path` and states state only what they change. Path data and view boxes are
//! judged by `fagent-vector`, so a commit takes exactly what layout can draw.
//!
//! Errors name the whole field, down to `props.path[2].stroke.color`, and quote at most
//! [`QUOTED`] characters of what was written: a path has up to 16 KiB.
use super::{
    scope::Resolver,
    stroke::{dash_offset, dash_pattern, one_of},
    values::*,
};
use crate::error::*;
use fagent_layout::MAX_MITER_LIMIT;
use fagent_vector::{limits::MAX_PARTS, scan_node, ViewBox};
use serde_json::{Map, Value};

/// Why a vector without `path` is refused. A read leaves it out, so this mostly answers a line
/// that was copied from one.
pub(super) const PATH_REQUIRED: &str = "A vector requires path. Tree reads leave it out: copy the node with duplicate_subtree, or read it with properties:[\"path\"]";
const ENTRY_KEYS: &str = "{d, fill?, stroke?, fillRule?, opacity?, op?}";
const STROKE_KEYS: &str = "{color, width?, cap?, join?, miterLimit?, dash?, dashOffset?, taper?}";
const OPS: [&str; 4] = ["union", "subtract", "intersect", "exclude"];
/// The most characters of a value that an error repeats.
const QUOTED: usize = 40;

fn invalid(field: impl AsRef<str>, message: impl AsRef<str>) -> StorageError {
    StorageError::validation(field.as_ref(), message.as_ref())
}

/// A paint that is stated and draws nothing.
pub(super) fn is_none(paint: &Value) -> bool {
    paint == "none"
}

impl Resolver<'_> {
    /// The value behind a reference at `field`; anything else stays for the checks to judge.
    fn vector_reference(&self, value: &mut Value, expected: &str, field: &str) -> Result<()> {
        // A gradient is no reference: the check says where it may stand.
        if value.is_object() && value.get("type").is_none() {
            *value = self.resolve_value(value, expected).map_err(|mut e| {
                e.field = Some(field.into());
                e
            })?;
        }
        Ok(())
    }

    /// The references of a vector's stroke at `field`, whole or a part of one. Its color may be a
    /// paint, that of an `entry` of `path` may not.
    pub(super) fn resolve_vector_stroke(
        &self,
        stroke: &mut Value,
        field: &str,
        entry: bool,
    ) -> Result<()> {
        if let Some(color) = stroke.get_mut("color").filter(|_| !entry) {
            let is_paint = color.get("type").is_some() || color.get("styleId").is_some();
            if is_paint {
                self.resolve_stroke_paint(color, &format!("{field}.color"))?;
            }
        }
        for (key, expected) in [("color", "color"), ("width", "dimension")] {
            if let Some(value) = stroke.as_object_mut().and_then(|s| s.get_mut(key)) {
                self.vector_reference(value, expected, &format!("{field}.{key}"))?;
            }
        }
        Ok(())
    }

    /// The references in the entries of a `path` list.
    pub(super) fn resolve_path(&self, path: &mut Value) -> Result<()> {
        for (i, entry) in path.as_array_mut().into_iter().flatten().enumerate() {
            let Some(entry) = entry.as_object_mut() else {
                continue;
            };
            for (key, expected) in [("fill", "color"), ("opacity", "number")] {
                if let Some(value) = entry.get_mut(key) {
                    self.vector_reference(value, expected, &format!("props.path[{i}].{key}"))?;
                }
            }
            if let Some(stroke) = entry.get_mut("stroke") {
                self.resolve_vector_stroke(stroke, &format!("props.path[{i}].stroke"), true)?;
            }
        }
        Ok(())
    }
}

/// Fills the `stroke` of each state up with what the resting one says: on a vector it is a patch,
/// so that a hover color alone does not thin the icon. Every reader of resolved properties gets
/// the whole stroke from here.
pub fn merge_state_strokes(props: &mut Map<String, Value>) {
    let Some(resting) = props.get("stroke").and_then(Value::as_object).cloned() else {
        return;
    };
    let states = props.get_mut("states").and_then(Value::as_object_mut);
    for state in states.into_iter().flat_map(Map::values_mut) {
        if let Some(stroke) = state.get_mut("stroke").and_then(Value::as_object_mut) {
            for (key, value) in &resting {
                stroke.entry(key).or_insert_with(|| value.clone());
            }
        }
    }
}

/// Checks the resolved stroke at `field`, or the part of one that a state or an `entry` of `path`
/// gives.
pub(super) fn stroke(value: &Value, field: &str, entry: bool) -> Result<()> {
    let stroke = value.as_object().ok_or_else(|| {
        let kind = if value.is_array() { ", not a list" } else { "" };
        invalid(
            field,
            format!("A vector takes one stroke {STROKE_KEYS}{kind}"),
        )
    })?;
    for (key, value) in stroke {
        let at = format!("{field}.{key}");
        match key.as_str() {
            "color" if value.get("type").is_some() => match entry {
                true => return Err(invalid(&at, "The stroke of an entry is solid; put any other paint on the vector's own stroke")),
                false => super::paint::check_paint(value, &at)?,
            },
            "color" => color(value).map_err(|_| {
                invalid(&at, match entry {
                    true => "Stroke color must be one #RGB, #RGBA, #RRGGBB or #RRGGBBAA, a color token or a solid fill style",
                    false => "Stroke color must be one #RGB, #RGBA, #RRGGBB or #RRGGBBAA, a color token, a fill style or a paint such as a gradient",
                })
            })?,
            "width" => number(value, 0., 100_000., &at).map_err(|_| {
                invalid(&at, "Stroke width must be one number 0..100000 in viewBox units, or a dimension token")
            })?,
            "cap" => one_of(value, &at, key, &["round", "butt", "square"])?,
            "join" => one_of(value, &at, key, &["round", "miter", "bevel"])?,
            "miterLimit" => number(value, 1., MAX_MITER_LIMIT.into(), &at).map_err(|_| {
                invalid(&at, format!("Stroke miterLimit must be a number 1..{MAX_MITER_LIMIT}: the longest miter in stroke widths"))
            })?,
            "dash" => dash_pattern(value, &at, "viewBox units")?,
            "dashOffset" => dash_offset(value, &at, "viewBox units")?,
            "taper" => taper(value, &at)?,
            "align" => return Err(invalid(&at, "A vector's stroke is centered on its path; use color, width, cap, join and dash")),
            key => {
                return Err(invalid(
                    &at,
                    format!("Unsupported stroke key '{}'; a vector's stroke takes color, width, cap, join, miterLimit, dash, dashOffset and taper", quoted(key)),
                ))
            }
        }
    }
    Ok(())
}

/// The two shares of a `taper` as the `f32` that a scene has.
fn shares(value: &Value) -> Option<[f32; 2]> {
    let [start, end] = &value.as_array()?[..] else {
        return None;
    };
    Some([start.as_f64()? as f32, end.as_f64()? as f32])
}

fn taper(value: &Value, field: &str) -> Result<()> {
    let is_share = |share: &f32| (0.0..=1.0).contains(share);
    let shares = shares(value).filter(|shares| shares.iter().all(is_share));
    match shares.is_some_and(|shares| shares != [0.0; 2]) {
        true => Ok(()),
        false => Err(invalid(field, "Stroke taper is [start, end]: the shares of the width, 0 to 1, where the path begins and where it ends, not both 0")),
    }
}

/// Fails where a taper meets a dash. One of them may be the vector's and the other that of an entry or a
/// state; an entry changes the stroke of a state as it does the one at rest.
pub(super) fn tapered(props: &Map<String, Value>) -> Result<()> {
    type Stroke<'a> = Option<&'a Map<String, Value>>;
    let tapers = |v: &Value| shares(v).is_some_and(|shares| shares != [1.0; 2]);
    let dashed = |v: &Value| v.as_array().is_some_and(|v| !v.is_empty());
    let meet = |under: Stroke<'_>, over: Stroke<'_>| {
        let of = |key: &str| over.and_then(|s| s.get(key)).or_else(|| under?.get(key));
        of("taper").is_some_and(tapers) && of("dash").is_some_and(dashed)
    };
    let refused = |stroke: String, entry: &str| {
        invalid(
            format!("{stroke}.taper"),
            format!("A tapered stroke has no dash: leave one of them out{entry} ([1,1] is no taper, [] no dash)"),
        )
    };
    let entries = props.get("path").and_then(Value::as_array);
    let entries = entries.into_iter().flatten().enumerate();
    let entries = entries.filter_map(|(i, entry)| Some((i, entry.get("stroke")?.as_object()?)));
    let resting = props.get("stroke").and_then(Value::as_object);
    if meet(resting, None) {
        return Err(refused("props.stroke".into(), ""));
    }
    for (i, entry) in entries.clone() {
        if meet(resting, Some(entry)) {
            return Err(refused(format!("props.path[{i}].stroke"), ""));
        }
    }
    let states = props.get("states").and_then(Value::as_object);
    for (name, state) in states.into_iter().flatten() {
        let Some(stroke) = state.get("stroke").and_then(Value::as_object) else {
            continue;
        };
        let field = format!("props.states.{name}.stroke");
        if meet(Some(stroke), None) {
            return Err(refused(field, ""));
        }
        let mut entries = entries.clone();
        if let Some((i, _)) = entries.find(|(_, entry)| meet(Some(stroke), Some(entry))) {
            return Err(refused(field, &format!(" of this and path[{i}]")));
        }
    }
    Ok(())
}

/// Checks a vector whose entries are one shape, for which one `op` is enough: what is painted is the
/// shape, so nothing but the vector's fill can paint it.
pub(super) fn joined(props: &Map<String, Value>) -> Result<()> {
    let entries = props.get("path").and_then(Value::as_array);
    let entries = entries.filter(|entries| entries.iter().any(|entry| entry.get("op").is_some()));
    let Some(entries) = entries else {
        return Ok(());
    };
    let first = entries[0].get("op").and_then(Value::as_str);
    if let Some(op) = first.filter(|op| *op != "union") {
        return Err(invalid(
            "props.path[0].op",
            format!("There is nothing before the first entry to {op} it with: op goes on the entries after it"),
        ));
    }
    for (i, entry) in entries.iter().enumerate() {
        let own = ["fill", "stroke", "opacity"]
            .into_iter()
            .find(|key| entry.get(key).is_some());
        if let Some(own) = own {
            return Err(invalid(
                format!("props.path[{i}].{own}"),
                "Entries with op are one shape, which the vector's own fill paints. Put what has another look into a second vector",
            ));
        }
    }
    let states = props.get("states").and_then(Value::as_object);
    let states = states
        .into_iter()
        .flatten()
        .filter(|(_, state)| state.get("stroke").is_some());
    let states = states.map(|(name, _)| format!("props.states.{name}.stroke"));
    let own = props.get("stroke").map(|_| "props.stroke".to_owned());
    match own.into_iter().chain(states).next() {
        Some(field) => Err(invalid(
            field,
            "A shape made by op has no outline to stroke. Write its outline as one path without op, and stroke that, in place of this vector or in a second one over it",
        )),
        None => Ok(()),
    }
}

/// Fails when nothing gives the stroke at `field` a color: it would not be drawn.
fn colored(stroke: &Value, inherited: bool, field: &str) -> Result<()> {
    match inherited || stroke.get("color").is_some() {
        true => Ok(()),
        false => Err(invalid(format!("{field}.color"), "Stroke requires color")),
    }
}

/// Checks what needs more than one key of the resolved `props`: every stroke has a color, its own
/// or that of the vector.
pub(super) fn stroke_colors(props: &Map<String, Value>) -> Result<()> {
    let resting = props.get("stroke");
    if let Some(resting) = resting {
        colored(resting, false, "props.stroke")?;
    }
    let entries = props.get("path").and_then(Value::as_array);
    for (i, entry) in entries.into_iter().flatten().enumerate() {
        if let Some(stroke) = entry.get("stroke").filter(|stroke| !is_none(stroke)) {
            colored(
                stroke,
                resting.is_some(),
                &format!("props.path[{i}].stroke"),
            )?;
        }
    }
    let states = props.get("states").and_then(Value::as_object);
    for (name, state) in states.into_iter().flatten() {
        if let Some(stroke) = state.get("stroke") {
            colored(stroke, false, &format!("props.states.{name}.stroke"))?;
        }
    }
    Ok(())
}

pub(super) fn view_box(value: &Value, field: &str) -> Result<()> {
    let values = value.as_array().filter(|values| values.len() <= 4);
    let values = values.and_then(|v| v.iter().map(Value::as_f64).collect::<Option<Vec<_>>>());
    match values.and_then(|values| ViewBox::new(&values)) {
        Some(_) => Ok(()),
        None => Err(invalid(field, ViewBox::RULE)),
    }
}

pub(super) fn fill_rule(value: &Value, field: &str) -> Result<()> {
    match value.as_str() {
        Some("nonzero" | "evenodd") => Ok(()),
        _ => Err(invalid(field, "fillRule must be nonzero or evenodd")),
    }
}

/// Checks a resolved `path`: path data, or a list of entries by name. Layout would read an entry
/// that is a list by position; here it is an error.
///
/// Reading the path data takes far longer than all other checks, and an icon may stand in thousands
/// of places, so without `read` only the paint of the entries is checked.
pub(super) fn path(value: &Value, read: bool) -> Result<()> {
    let (parts, listed) = match value {
        Value::String(d) => (vec![d.as_str()], false),
        // More entries fail by their number before any is read.
        Value::Array(entries) if entries.len() > MAX_PARTS => (vec![""; entries.len()], true),
        Value::Array(entries) => {
            let entries = entries.iter().enumerate();
            let parts: Result<Vec<&str>> = entries.map(|(i, v)| entry(v, i)).collect();
            (parts?, true)
        }
        _ => {
            return Err(invalid(
                "props.path",
                format!("path takes SVG path data, or a list of 1 to {MAX_PARTS} {ENTRY_KEYS}, bottom first"),
            ))
        }
    };
    if !read {
        return Ok(());
    }
    scan_node(&parts).map(drop).map_err(|e| match e.part {
        Some(part) if listed => invalid(format!("props.path[{part}].d"), e.error.to_string()),
        _ => invalid("props.path", e.error.to_string()),
    })
}

/// Checks one entry of a `path` list but for its path data, which it returns.
fn entry(value: &Value, index: usize) -> Result<&str> {
    let at = format!("props.path[{index}]");
    let entry = value
        .as_object()
        .ok_or_else(|| invalid(&at, format!("An entry of path is an object {ENTRY_KEYS}")))?;
    for (key, value) in entry {
        let field = format!("{at}.{}", quoted(key));
        match key.as_str() {
            "d" => {}
            "fill" if is_none(value) => {}
            "fill" if value.get("type").is_some() => {
                return Err(invalid(&field, "The fill of an entry is solid; put any other paint on the vector's own fill"))
            }
            "fill" => color(value).map_err(|_| {
                invalid(&field, "The fill of an entry must be #RGB, #RGBA, #RRGGBB or #RRGGBBAA, a color token, a solid fill style or \"none\"")
            })?,
            "stroke" if is_none(value) => {}
            "stroke" => stroke(value, &field, true)?,
            "fillRule" => fill_rule(value, &field)?,
            "opacity" => number(value, 0., 1., &field)?,
            "op" if value.as_str().is_some_and(|op| OPS.contains(&op)) => {}
            "op" => return Err(invalid(&field, format!("op must be {}: what the entry does with what those before it cover", OPS.join(", ")))),
            _ => {
                return Err(invalid(
                    &field,
                    format!("Unsupported key '{}'; an entry of path takes d, fill, stroke, fillRule, opacity and op", quoted(key)),
                ))
            }
        }
    }
    let d = entry.get("d").and_then(Value::as_str);
    d.ok_or_else(|| {
        invalid(
            format!("{at}.d"),
            "An entry of path requires d, its SVG path data",
        )
    })
}

/// The start of `text`, which may be a whole path in the wrong place.
pub(super) fn quoted(text: &str) -> String {
    match text.char_indices().nth(QUOTED) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}
