//! What a paint may be: a solid color or an object whose `type` names the kind, each kind with
//! its keys and limits in a file below this one. Errors name the place in the property that the
//! paint is for (`fill.stops[1]`, `fill[2].opacity`). Color-only contexts still use `resolve_value`.
mod gradient;
mod image;
pub(super) mod made;

use super::{scope::Resolver, values::*};
use crate::{
    error::*,
    model::NodeKind,
    paint_catalog::{paint_spec, IN_A_LIST, OF_ANY, PAINTS},
    Style,
};
use fagent_layout::{Paint, MAX_FILLS};
use serde::Deserialize;
use serde_json::Value;

impl Resolver<'_> {
    /// `value`, a paint or a list of them, with literals for its tokens and styles; `field` is the
    /// property it is for.
    pub(super) fn resolve_fill(&self, value: &Value, field: &str) -> Result<Value> {
        let style = self.fill_style(value, field)?;
        // A list in a list is refused where its entries are resolved.
        let list = style.map_or(value, |style| &style.value).as_array();
        let Some(list) = list else {
            return self.resolve_paint(value, field);
        };
        let entry = |(i, paint): (usize, &Value)| {
            let place = format!("{field}[{i}]");
            self.resolve_paint(paint, &place).map_err(|mut e| {
                // What is not said about a key of the paint is about the paint.
                let inside = e.field.take().filter(|at| at.starts_with(&place));
                e.field = Some(inside.unwrap_or(place));
                e
            })
        };
        list.iter().enumerate().map(entry).collect()
    }

    /// The fill style that `value` refers to, if it does.
    fn fill_style(&self, value: &Value, field: &str) -> Result<Option<&Style>> {
        let Some(id) = value.get("styleId").and_then(Value::as_str) else {
            return Ok(None);
        };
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
        Ok(Some(style))
    }

    /// `value`, one paint, with literals for its tokens and styles.
    pub(super) fn resolve_paint(&self, value: &Value, field: &str) -> Result<Value> {
        if let Some(style) = self.fill_style(value, field)? {
            if style.value.is_array() {
                let message =
                    "This fill style is a list, which only a whole fill can be; name its paints here";
                return Err(StorageError::validation(field, message));
            }
            return self.resolve_paint(&style.value, field);
        }
        if value.get("type").is_none() && (!value.is_object() || value.get("tokenId").is_some()) {
            return self.resolve_value(value, "color");
        }
        let mut resolved = match value["type"] == "image" {
            true => self.resolve_image(value, field)?,
            false => value.clone(),
        };
        for (key, expected) in [("color", "color"), ("opacity", "number")] {
            if let Some(v) = resolved.get_mut(key).filter(|v| v.is_object()) {
                *v = self.resolve_value(v, expected).map_err(|mut e| {
                    e.field = Some(format!("{field}.{key}"));
                    e
                })?;
            }
        }
        if let Some("noise" | "pattern" | "mesh") = value["type"].as_str() {
            self.resolve_made(&mut resolved, field)?;
        }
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

    /// The one color of a fill style, for what takes no other paint.
    pub(super) fn style_color(&self, style: &Style) -> Result<Value> {
        let kind = style.value.get("type").and_then(Value::as_str);
        if kind == Some("solid") {
            // Its color is none of another style, which could lead back to this one without an end.
            no_alias(&style.value["color"])?;
            let paint = self.resolve_paint(&style.value, "color")?;
            check_paint(&paint, "color")?;
            // Its opacity is in the alpha of that.
            return Ok(Paint::deserialize(&paint)?.as_solid().into());
        }
        if style.value.is_array() || style.value.get("type").is_some() {
            let spec = kind.and_then(paint_spec);
            let noun = match (style.value.is_array(), spec) {
                (true, _) => "a list of fills".into(),
                (false, Some(spec)) => spec.noun(),
                (false, None) => "no solid color".into(),
            };
            let message = format!("Color must be a solid color; the fill style is {noun}");
            return Err(StorageError::validation("color", &message));
        }
        self.resolve_value(&style.value, "color")
    }
}

/// Fails for a color in a fill style that names a style.
pub(super) fn no_alias(color: &Value) -> Result<()> {
    match color.get("styleId") {
        Some(_) => Err(StorageError::validation(
            "style.value",
            "Style aliases are not supported: the color of a solid paint in a style is a hex color or a color token",
        )),
        None => Ok(()),
    }
}

/// Checks the resolved `fill` of a `kind` node.
pub(super) fn check_fill(v: &Value, field: &str, kind: &NodeKind) -> Result<()> {
    let Some(list) = v.as_array() else {
        return check_paint(v, field);
    };
    if *kind == NodeKind::Text {
        let message = "A text has one fill; a list needs a box or a vector";
        return Err(StorageError::validation(field, message));
    }
    if list.len() > MAX_FILLS {
        let message =
            format!("A list has up to {MAX_FILLS} fills, bottom first; [] is transparent");
        return Err(StorageError::validation(field, &message));
    }
    let mut entries = list.iter().enumerate();
    entries.try_for_each(|(i, paint)| check(paint, &format!("{field}[{i}]"), true))
}

/// Checks a resolved paint that stands alone.
pub(super) fn check_paint(v: &Value, field: &str) -> Result<()> {
    check(v, field, false)
}

/// `listed`: others are below it, for a blend mode to work on.
fn check(v: &Value, field: &str, listed: bool) -> Result<()> {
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
    if o.contains_key("blendMode") && !listed {
        return Err(bad(".blendMode", "A paint has a blend mode only in a list, over other fills: [\"#ffffff\", {…, \"blendMode\":\"multiply\"}]. The whole node has its own blendMode"));
    }
    let known = |k: &str| spec.keys.contains(&k) || [OF_ANY, IN_A_LIST].contains(&k);
    if let Some(key) = o.keys().find(|k| !known(k)) {
        let takes = [&spec.keys[1..], &[OF_ANY]].concat().join(", ");
        let message = format!("Unsupported key of {}, which takes {takes}", spec.noun());
        return Err(bad(&format!(".{key}"), &message));
    }
    if let Some(opacity) = o.get(OF_ANY) {
        number(opacity, 0., 1., &format!("{field}.{OF_ANY}"))?;
    }
    if let Some(mode) = o.get(IN_A_LIST) {
        super::blend::blend_mode(mode, &format!("{field}.{IN_A_LIST}"))?;
    }
    match spec.kind {
        "solid" => {
            let message =
                "A solid paint needs a color: #RGB, #RGBA, #RRGGBB, #RRGGBBAA or a color token";
            let own = o.get("color").filter(|own| color(own).is_ok());
            own.map(drop).ok_or_else(|| bad(".color", message))
        }
        "image" => image::check(o, field),
        "noise" | "pattern" | "mesh" => made::check(o, field),
        _ => gradient::check(o, field),
    }
}
