//! What a paint may be: a solid color or an object whose `type` names the kind, each kind with
//! its keys and limits in a file below this one. Errors name the place in the property that the
//! paint is for (`fill.stops[1]`). Color-only contexts still use `resolve_value`.
mod gradient;
mod image;

use super::{scope::Resolver, values::*};
use crate::{
    error::*,
    paint_catalog::{paint_spec, PAINTS},
};
use serde_json::Value;

impl Resolver<'_> {
    /// `value` with literals for its tokens and styles; `field` is the property it is for.
    pub(super) fn resolve_paint(&self, value: &Value, field: &str) -> Result<Value> {
        if let Some(id) = value.get("styleId").and_then(Value::as_str) {
            if value.as_object().is_none_or(|o| o.len() != 1) {
                return Err(StorageError::validation(
                    field,
                    "A fill style reference has exactly one ID",
                ));
            }
            let style = (self.lookup.style(id))
                .ok_or_else(|| super::missing::style(self.lookup, id, Some("fill")))?;
            if style.kind != "fill" {
                return Err(StorageError::validation(
                    "styleId",
                    "A fill property requires a fill style",
                ));
            }
            if style.value.get("styleId").is_some() {
                return Err(StorageError::validation(
                    "style.value",
                    "Style aliases are not supported",
                ));
            }
            return self.resolve_paint(&style.value, field);
        }
        if value.get("type").is_none() && (!value.is_object() || value.get("tokenId").is_some()) {
            return self.resolve_value(value, "color");
        }
        if value["type"] == "image" {
            return self.resolve_image(value, field);
        }
        let mut resolved = value.clone();
        if let Some(stops) = resolved.get_mut("stops").and_then(Value::as_array_mut) {
            for (i, stop) in stops.iter_mut().enumerate() {
                if let Some(pair) = stop.as_array_mut().filter(|p| p.len() == 2) {
                    if pair[1].get("styleId").is_some() {
                        return Err(StorageError::validation(
                            &format!("{field}.stops[{i}]"),
                            "Stop colors accept color tokens, not fill styles",
                        ));
                    }
                    pair[1] = self.resolve_value(&pair[1], "color").map_err(|mut e| {
                        e.field = Some(format!("{field}.stops[{i}]"));
                        e
                    })?;
                }
            }
        }
        Ok(resolved)
    }
}

/// Checks a resolved paint. `text`: it is for glyphs, which take solids only.
pub(super) fn check_paint(v: &Value, field: &str, text: bool) -> Result<()> {
    if v.is_string() {
        return color(v);
    }
    let bad =
        |key: &str, message: &str| StorageError::validation(&format!("{field}{key}"), message);
    let o = v
        .as_object()
        .ok_or_else(|| bad("", "Fill must be a solid color or an object with a type"))?;
    let spec = o.get("type").and_then(Value::as_str).and_then(paint_spec);
    let spec = spec.ok_or_else(|| {
        let kinds: Vec<_> = PAINTS.iter().map(|spec| spec.kind).collect();
        bad(
            ".type",
            &format!("Paint type must be one of {}", kinds.join(", ")),
        )
    })?;
    if text {
        return Err(bad(".type", "Gradient fill is not supported on text yet; use a solid color, or put the gradient on a frame behind the text"));
    }
    if let Some(key) = o.keys().find(|k| !spec.keys.contains(&k.as_str())) {
        let takes = spec.keys[1..].join(", ");
        let message = format!("Unsupported key of {}, which takes {takes}", spec.noun());
        return Err(bad(&format!(".{key}"), &message));
    }
    match spec.kind {
        "image" => image::check(o, field),
        _ => gradient::check(o, field),
    }
}
