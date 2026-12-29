//! CSS box-shadow layers, in authored top-to-bottom order; on text those of text-shadow.
use super::{scope::Resolver, values::*};
use crate::error::*;
use fagent_layout::MAX_TEXT_SHADOWS;
use serde_json::Value;

impl Resolver<'_> {
    pub(super) fn resolve_shadow(&self, value: &mut Value) -> Result<()> {
        for (i, layer) in value.as_array_mut().into_iter().flatten().enumerate() {
            for key in ["x", "y", "blur", "spread", "color"] {
                if let Some(v) = layer.get_mut(key) {
                    let expected = match key {
                        "color" => "color",
                        "blur" => "dimension",
                        _ => "number",
                    };
                    *v = self.resolve_value(v, expected).map_err(|mut e| {
                        e.field = Some(format!("shadow[{i}].{key}"));
                        e
                    })?;
                }
            }
        }
        Ok(())
    }
}
/// Why a vector takes no `subject`.
pub(super) fn needs_box(subject: &str) -> String {
    format!("{subject} requires a frame, group, rectangle, text or image node; wrap the vector in a frame to give it a box shadow")
}

/// Every key of a layer.
const SHADOW_KEYS: [&str; 8] = [
    "x",
    "y",
    "blur",
    "spread",
    "color",
    "inset",
    "blendMode",
    "showBehind",
];

/// `text`: it is for glyphs, which cannot spread and have nothing inside.
pub(super) fn shadow(v: &Value, text: bool) -> Result<()> {
    if text && v.as_array().is_some_and(|a| a.len() > MAX_TEXT_SHADOWS) {
        let message = format!("Text takes up to {MAX_TEXT_SHADOWS} shadow layers");
        return Err(StorageError::validation("shadow", &message));
    }
    let layers = v.as_array().filter(|a| a.len() <= 8).ok_or_else(|| StorageError::validation("shadow", "Shadow is an array of up to 8 layers [{x, y, blur, spread, color, inset, blendMode, showBehind}], first on top like CSS box-shadow"))?;
    for (i, layer) in layers.iter().enumerate() {
        let field = |k: &str| format!("shadow[{i}].{k}");
        let layer = layer
            .as_object()
            .ok_or_else(|| StorageError::validation("shadow", "Shadow layers must be objects"))?;
        if let Some(key) = layer.keys().find(|k| !SHADOW_KEYS.contains(&k.as_str())) {
            let (last, others) = SHADOW_KEYS.split_last().expect("there are some");
            let keys = format!("{} and {last}", others.join(", "));
            return Err(StorageError::validation(
                &field(key),
                &format!("Unsupported shadow key; a layer takes {keys}"),
            ));
        }
        let ink = layer.get("color").ok_or_else(|| {
            StorageError::validation(&field("color"), "Shadow layer requires color")
        })?;
        color(ink).map_err(|_| {
            StorageError::validation(&field("color"), "Shadow color must be a solid hex color")
        })?;
        for (key, min, max) in [
            ("x", -10000., 10000.),
            ("y", -10000., 10000.),
            ("blur", 0., 1000.),
            ("spread", -1000., 1000.),
        ] {
            if let Some(v) = layer.get(key) {
                number(v, min, max, &field(key))?;
            }
        }
        for key in ["inset", "showBehind"] {
            if layer.get(key).is_some_and(|v| !v.is_boolean()) {
                return Err(StorageError::validation(
                    &field(key),
                    &format!("Shadow {key} must be true or false"),
                ));
            }
        }
        if let Some(mode) = layer.get("blendMode") {
            super::blend::blend_mode(mode, &field("blendMode"))?;
        }
        let is_on = |key: &str| layer.get(key) == Some(&Value::Bool(true));
        if is_on("showBehind") && (text || is_on("inset")) {
            let message = match text {
                true => "A shadow on text is always there behind the glyphs; leave showBehind out",
                false => "Only an outer shadow is cut under its box; an inset one always shows",
            };
            return Err(StorageError::validation(&field("showBehind"), message));
        }
        if !text {
            continue;
        }
        let spread = layer.get("spread").and_then(Value::as_f64);
        for (key, set) in [
            ("spread", spread.is_some_and(|v| v != 0.)),
            ("inset", is_on("inset")),
        ] {
            if set {
                let message = format!("A shadow on text follows its glyphs and has no {key}, like CSS text-shadow; put a box shadow on a frame around the text");
                return Err(StorageError::validation(&field(key), &message));
            }
        }
    }
    Ok(())
}
