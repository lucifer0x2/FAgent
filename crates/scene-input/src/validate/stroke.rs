//! The `stroke` property: `{color, width?, align?, dash?, dashOffset?, cap?}` where color and width
//! take one value or 1–4 in CSS order [top, right, bottom, left], and `dash` is one to four pairs of
//! lengths in px (`[]` for solid). A list of up to 4 such objects paints them in order, bottom first.
use super::{scope::Resolver, values::*};
use crate::error::*;
use fagent_layout::{Dash, MAX_DASH_OFFSET, MAX_STROKES};
use serde_json::Value;

const SIDES: &str = "1–4 of them in CSS shorthand [top, right, bottom, left]";

impl Resolver<'_> {
    /// Replaces token and style references in `stroke.color` and `stroke.width` (per entry
    /// of a list, as `stroke[i].<key>`) with literals. A malformed shape is left as authored
    /// for `validate_stroke` to report.
    pub(super) fn resolve_stroke(&self, stroke: &mut Value) -> Result<()> {
        match stroke {
            Value::Array(list) => list
                .iter_mut()
                .enumerate()
                .try_for_each(|(i, entry)| self.resolve_entry(entry, &format!("stroke[{i}]"))),
            entry => self.resolve_entry(entry, "stroke"),
        }
    }

    fn resolve_entry(&self, stroke: &mut Value, field: &str) -> Result<()> {
        let Some(stroke) = stroke.as_object_mut() else {
            return Ok(());
        };
        for (key, expected) in [("color", "color"), ("width", "dimension")] {
            let Some(value) = stroke.get_mut(key) else {
                continue;
            };
            self.resolve_quad(value, expected, &format!("{field}.{key}"))?;
        }
        Ok(())
    }
}

/// Checks a resolved `stroke`: one object, or a list of up to [`MAX_STROKES`] objects whose
/// errors name `stroke[i].<key>`.
pub(super) fn validate_stroke(v: &Value) -> Result<()> {
    let Some(list) = v.as_array() else {
        return validate_entry(v);
    };
    if list.len() > MAX_STROKES || !list.iter().all(Value::is_object) {
        return Err(shape_error());
    }
    for (i, entry) in list.iter().enumerate() {
        validate_entry(entry).map_err(|mut e| {
            e.field = e
                .field
                .as_deref()
                .and_then(|f| f.strip_prefix("stroke"))
                .map(|rest| format!("stroke[{i}]{rest}"));
            e
        })?;
    }
    Ok(())
}

fn shape_error() -> StorageError {
    StorageError::validation(
        "stroke",
        "Stroke must be an object {color, width?, align?, dash?, dashOffset?, cap?} or a list of up to 4, bottom first",
    )
}

/// Checks one resolved stroke object. Errors name `stroke.<key>`, never `props.stroke`,
/// which is reserved for the key-level check.
fn validate_entry(v: &Value) -> Result<()> {
    let stroke = v.as_object().ok_or_else(shape_error)?;
    const KEYS: [&str; 6] = ["color", "width", "align", "dash", "dashOffset", "cap"];
    if let Some(key) = stroke.keys().find(|key| !KEYS.contains(&key.as_str())) {
        let lower = key.to_ascii_lowercase();
        let hint = if lower == "style" || lower.contains("dash") {
            "; for a dashed stroke use dash:[on, off]"
        } else if matches!(lower.as_str(), "join" | "miterlimit") {
            "; the corners of a box are those of its radius"
        } else {
            ""
        };
        return Err(StorageError::validation(
            &format!("stroke.{key}"),
            &format!(
                "Unsupported stroke key '{key}'; stroke takes color, width, align, dash, dashOffset and cap{hint}"
            ),
        ));
    }
    let color_message = format!(
        "Stroke color must be #RGB, #RGBA, #RRGGBB or #RRGGBBAA, a color token, a fill style, or {SIDES}"
    );
    let color_value = stroke
        .get("color")
        .ok_or_else(|| StorageError::validation("stroke.color", "Stroke requires color"))?;
    super::quad::quad(color_value, |c| color(c).is_ok())
        .then_some(())
        .ok_or_else(|| StorageError::validation("stroke.color", &color_message))?;
    if let Some(width) = stroke.get("width") {
        let message =
            format!("Stroke width must be a number 0..100000, a dimension token, or {SIDES}");
        super::quad::quad(width, |w| number(w, 0., 100_000., "stroke.width").is_ok())
            .then_some(())
            .ok_or_else(|| StorageError::validation("stroke.width", &message))?;
    }
    if let Some(align) = stroke.get("align") {
        if !matches!(align.as_str(), Some("inside" | "center" | "outside")) {
            return Err(StorageError::validation(
                "stroke.align",
                "Stroke align must be inside, center or outside",
            ));
        }
    }
    if let Some(offset) = stroke.get("dashOffset") {
        dash_offset(offset, "stroke.dashOffset", "px")?;
    }
    if let Some(cap) = stroke.get("cap") {
        one_of(cap, "stroke.cap", "cap", &["butt", "round", "square"])?;
    }
    // `dash: []` (and a stored `dash: null`) is a solid stroke. An instance override merges
    // stroke keys as given, so `{"stroke":{"dash":[]}}` removes a master's dash; the array
    // survives merge writes, which delete a `null`.
    if let Some(dash) = stroke.get("dash").filter(|d| !solid_dash(d)) {
        validate_dash(dash, color_value, stroke.get("width"))?;
    }
    Ok(())
}

/// `null` or `[]`: no dash.
fn solid_dash(dash: &Value) -> bool {
    dash.is_null() || dash.as_array().is_some_and(Vec::is_empty)
}

/// Checks a `dash` at `field`: one to four pairs of literal lengths in `units`, or solid. Lengths are
/// checked as the `f32` the scene carries, like layout and the painters do.
pub(super) fn dash_pattern(dash: &Value, field: &str, units: &str) -> Result<()> {
    let lengths = dash.as_array().map(Vec::as_slice).unwrap_or_default();
    let lengths: Option<Vec<f32>> = lengths.iter().map(|v| Some(v.as_f64()? as f32)).collect();
    let pattern = lengths.and_then(|lengths| Dash::new(&lengths));
    if solid_dash(dash) || pattern.is_some_and(|dash| dash.valid()) {
        return Ok(());
    }
    let message = format!("Stroke dash must be [on, off] or up to 4 such pairs: lengths in {units}, each greater than 0 and at most 10000, or [] for solid");
    Err(StorageError::validation(field, &message))
}

pub(super) fn dash_offset(offset: &Value, field: &str, units: &str) -> Result<()> {
    let most = f64::from(MAX_DASH_OFFSET);
    number(offset, -most, most, field).map_err(|_| {
        let message = format!("Stroke dashOffset must be a number -{most}..{most}: how far into the dash the stroke begins, in {units}");
        StorageError::validation(field, &message)
    })
}

/// Checks that `value`, a stroke's `key` at `field`, is one of `names`.
pub(super) fn one_of(value: &Value, field: &str, key: &str, names: &[&str]) -> Result<()> {
    if value.as_str().is_some_and(|name| names.contains(&name)) {
        return Ok(());
    }
    let message = format!("Stroke {key} must be {}", names.join(", "));
    Err(StorageError::validation(field, &message))
}

/// A dash runs around the whole box, so it needs one width and one color on every side (checked after
/// their own validation).
fn validate_dash(dash: &Value, color: &Value, width: Option<&Value>) -> Result<()> {
    dash_pattern(dash, "stroke.dash", "px")?;
    if width.is_some_and(|w| !uniform(w, |a, b| a.as_f64() == b.as_f64())) {
        return Err(StorageError::validation(
            "stroke.dash",
            "A dashed stroke needs one width on every side",
        ));
    }
    if !uniform(color, |a, b| a == b) {
        return Err(StorageError::validation(
            "stroke.dash",
            "A dashed stroke needs one color on every side",
        ));
    }
    Ok(())
}

/// Whether every part of a scalar or 1–4 shorthand equals the first one.
fn uniform(v: &Value, same: impl Fn(&Value, &Value) -> bool) -> bool {
    match v.as_array() {
        Some(parts) => parts.iter().all(|p| same(p, &parts[0])),
        None => true,
    }
}
