//! The `stroke` property: `{color, width?, align?, dash?}` where color and width take one
//! value or 1–4 in CSS order [top, right, bottom, left], color also one paint for all sides, and
//! `dash` is `[on, off]` in px (`[]` for solid). A list of up to 4 such objects paints them in order,
//! bottom first. The glyphs of a text have one stroke, of one width and one paint.
use super::{scope::Resolver, values::*};
use crate::error::*;
use fagent_layout::MAX_STROKES;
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
            let field = format!("{field}.{key}");
            // One paint for every side: written out, or a fill style that is one.
            let paint = value.get("type").is_some() || value.get("styleId").is_some();
            if key == "color" && paint {
                self.resolve_stroke_paint(value, &field)?;
            } else {
                self.resolve_quad(value, expected, &field)?;
            }
        }
        Ok(())
    }

    /// Resolves a paint in the place of a color, or a fill style that may be one.
    pub(super) fn resolve_stroke_paint(&self, value: &mut Value, field: &str) -> Result<()> {
        *value = self.resolve_paint(value, field).map_err(|mut e| {
            if !e.field.as_deref().is_some_and(|at| at.starts_with(field)) {
                e.field = Some(field.into());
            }
            e
        })?;
        Ok(())
    }
}

/// Checks a resolved `stroke`: one object, or a list of up to [`MAX_STROKES`] objects whose
/// errors name `stroke[i].<key>`.
/// `text`: it is for glyphs.
pub(super) fn validate_stroke(v: &Value, text: bool) -> Result<()> {
    let Some(list) = v.as_array() else {
        return validate_entry(v, text);
    };
    if text && list.len() > 1 {
        let message = "Text takes one stroke, or [] for none";
        return Err(StorageError::validation("stroke", message));
    }
    if list.len() > MAX_STROKES || !list.iter().all(Value::is_object) {
        return Err(shape_error());
    }
    for (i, entry) in list.iter().enumerate() {
        validate_entry(entry, text).map_err(|mut e| {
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
        "Stroke must be an object {color, width?, align?, dash?} or a list of up to 4, bottom first",
    )
}

/// Checks one resolved stroke object. Errors name `stroke.<key>`, never `props.stroke`,
/// which is reserved for the key-level check.
fn validate_entry(v: &Value, text: bool) -> Result<()> {
    let stroke = v.as_object().ok_or_else(shape_error)?;
    if let Some(key) = stroke
        .keys()
        .find(|k| !matches!(k.as_str(), "color" | "width" | "align" | "dash"))
    {
        let lower = key.to_ascii_lowercase();
        let hint = if lower == "style" || lower.contains("dash") {
            "; for a dashed stroke use dash:[on, off]"
        } else {
            ""
        };
        return Err(StorageError::validation(
            &format!("stroke.{key}"),
            &format!(
                "Unsupported stroke key '{key}'; stroke takes color, width, align and dash{hint}"
            ),
        ));
    }
    let color_message = format!(
        "Stroke color must be #RGB, #RGBA, #RRGGBB or #RRGGBBAA, a color token, a fill style, {SIDES}, or one paint such as a gradient"
    );
    let color_value = stroke
        .get("color")
        .ok_or_else(|| StorageError::validation("stroke.color", "Stroke requires color"))?;
    if color_value.is_object() {
        super::paint::check_paint(color_value, "stroke.color")?;
    } else {
        super::quad::quad(color_value, |c| color(c).is_ok())
            .then_some(())
            .ok_or_else(|| StorageError::validation("stroke.color", &color_message))?;
    }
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
    // `dash: []` (and a stored `dash: null`) is a solid stroke. An instance override merges
    // stroke keys as given, so `{"stroke":{"dash":[]}}` removes a master's dash; the array
    // survives merge writes, which delete a `null`.
    let dash = stroke.get("dash").filter(|d| !solid_dash(d));
    if text {
        return on_text(color_value, stroke.get("width"), dash.is_some());
    }
    if let Some(dash) = dash {
        validate_dash(dash, color_value, stroke.get("width"))?;
    }
    Ok(())
}

/// Glyphs have no sides, and a dash has nowhere to begin on them.
fn on_text(color: &Value, width: Option<&Value>, dashed: bool) -> Result<()> {
    let one = |key: &str, message: &str| Err(StorageError::validation(key, message));
    if !uniform(color, |a, b| a == b) {
        return one(
            "stroke.color",
            "A stroke on text has one color or one paint",
        );
    }
    if width.is_some_and(|w| !uniform(w, |a, b| a.as_f64() == b.as_f64())) {
        return one("stroke.width", "A stroke on text has one width");
    }
    if dashed {
        return one("stroke.dash", "A stroke on text cannot be dashed");
    }
    Ok(())
}

/// `null` or `[]`: no dash.
pub(super) fn solid_dash(dash: &Value) -> bool {
    dash.is_null() || dash.as_array().is_some_and(Vec::is_empty)
}

/// `[on, off]`: two literal lengths in px. A dash runs around the whole box, so it needs
/// one width and one color on every side (checked after their own validation). Lengths are
/// checked as the `f32` the scene carries, like layout and the painters do.
fn validate_dash(dash: &Value, color: &Value, width: Option<&Value>) -> Result<()> {
    let pair = dash.as_array().and_then(|d| match d.as_slice() {
        [on, off] => Some([on.as_f64()? as f32, off.as_f64()? as f32]),
        _ => None,
    });
    if !pair.is_some_and(fagent_layout::valid_dash) {
        return Err(StorageError::validation(
            "stroke.dash",
            "Stroke dash must be [on, off]: two lengths in px, each greater than 0 and at most 10000, or [] for solid",
        ));
    }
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
