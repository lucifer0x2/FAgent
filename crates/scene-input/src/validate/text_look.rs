//! The text properties that hold several values: OpenType features, variation axes, and a decoration
//! with a look of its own. For text nodes and text styles alike.
use super::{scope::Resolver, values::*};
use crate::error::*;
use fagent_layout::{
    valid_tag, MAX_AXES, MAX_DECORATION, MAX_FEATURES, MAX_FEATURE_VALUE, OWN_AXES,
};
use serde_json::{json, Map, Value};

pub(super) const KEYS: [&str; 3] = ["fontFeatures", "fontVariations", "textDecoration"];

const LINES: [&str; 3] = ["none", "underline", "line-through"];
const STYLES: [&str; 5] = ["solid", "double", "dotted", "dashed", "wavy"];
const LOOK: [&str; 6] = ["line", "style", "thickness", "offset", "color", "skipInk"];

impl Resolver<'_> {
    /// Puts literals in the place of the tokens and styles in `value`, which is that of one of the
    /// [`KEYS`]. A malformed value is left for [`check`].
    pub(super) fn resolve_text_look(&self, key: &str, value: &mut Value) -> Result<()> {
        for (inner, v) in value.as_object_mut().into_iter().flatten() {
            let expected = match (key, inner.as_str()) {
                ("textDecoration", "color") => "color",
                ("textDecoration", "thickness") => "dimension",
                ("textDecoration", "offset") | ("fontFeatures" | "fontVariations", _) => "number",
                _ => continue,
            };
            if !v.is_object() {
                continue;
            }
            *v = self.resolve_value(v, expected).map_err(|mut e| {
                e.field = Some(format!("{key}.{inner}"));
                e
            })?;
            // Numbers of tokens may be written as 1.0.
            let whole = v.as_f64().filter(|n| *n >= 0.0 && n.fract() == 0.0);
            if let (Some(whole), "fontFeatures") = (whole, key) {
                *v = json!(whole as u64);
            }
        }
        Ok(())
    }

    /// Whether the font of a text, whose `props` are resolved, has the axes it sets, and the values
    /// lie on them. Of a font whose axes are not known the scene says it.
    pub(super) fn check_axes(&self, props: &Map<String, Value>) -> Result<()> {
        let Some(set) = props.get("fontVariations").and_then(Value::as_object) else {
            return Ok(());
        };
        let font = props.get("fontId").and_then(Value::as_str);
        let font = font.and_then(|id| self.lookup.font(id));
        let Some((font, axes)) = font.and_then(|font| Some((font, font.axes.as_ref()?))) else {
            return Ok(());
        };
        for (tag, value) in set {
            let field = format!("fontVariations.{tag}");
            let Some(axis) = axes.iter().find(|axis| axis.tag == *tag) else {
                let free = axes.iter().filter(|a| !OWN_AXES.contains(&a.tag.as_str()));
                let free: Vec<String> = free
                    .map(|a| format!("{} {}..{}", a.tag, a.min, a.max))
                    .collect();
                let has = match free.is_empty() {
                    true => "it has none to set".to_owned(),
                    false => format!("it has {}", free.join(", ")),
                };
                let message = format!("Font `{}` has no axis `{tag}`; {has}", font.id);
                let mut error = StorageError::new("FONT_AXIS_MISSING", &message);
                error.field = Some(field);
                return Err(error);
            };
            let value = value.as_f64().unwrap_or_default() as f32;
            if !(axis.min..=axis.max).contains(&value) {
                let message = format!(
                    "`{tag}` of font `{}` goes from {} to {}",
                    font.id, axis.min, axis.max
                );
                return Err(StorageError::validation(&field, &message));
            }
        }
        Ok(())
    }
}

/// Checks the resolved value of one of the [`KEYS`]. Errors name `<key>.<inner key>`.
pub(super) fn check(key: &str, value: &Value) -> Result<()> {
    match key {
        "fontFeatures" => tags(key, value, MAX_FEATURES, |_, v| {
            v.as_u64().is_some_and(|v| v <= MAX_FEATURE_VALUE.into())
                .then_some(())
                .ok_or("A feature takes an integer 0..255: 0 off, 1 on, more to choose one of several alternates".into())
        }),
        "fontVariations" => tags(key, value, MAX_AXES, |tag, v| {
            if let Some(own) = OWN_AXES.iter().position(|own| *own == tag) {
                let instead = [
                    "set fontWeight instead",
                    "set fontStyle instead",
                    "it follows fontSize by itself",
                ][own];
                return Err(format!("'{tag}' is not set here; {instead}"));
            }
            number(v, -100_000., 100_000., key).map_err(|_| "An axis takes a number".into())
        }),
        _ => decoration(value),
    }
}

fn tags(
    key: &str,
    value: &Value,
    most: usize,
    fits: impl Fn(&str, &Value) -> std::result::Result<(), String>,
) -> Result<()> {
    let example = match key {
        "fontFeatures" => r#"{"tnum":1,"liga":0}"#,
        _ => r#"{"wdth":85}"#,
    };
    let set = value.as_object().filter(|set| set.len() <= most);
    let set = set.ok_or_else(|| {
        let message = format!("{key} is an object of up to {most} tags such as {example}");
        StorageError::validation(key, &message)
    })?;
    for (tag, v) in set {
        let field = format!("{key}.{tag}");
        if !valid_tag(tag) {
            let message = format!("A tag has four ASCII characters, as in {example}");
            return Err(StorageError::validation(&field, &message));
        }
        fits(tag, v).map_err(|message| StorageError::validation(&field, &message))?;
    }
    Ok(())
}

fn decoration(value: &Value) -> Result<()> {
    let known = |v: &Value, all: &[&str]| v.as_str().is_some_and(|v| all.contains(&v));
    let Some(look) = value.as_object() else {
        return match known(value, &LINES) {
            true => Ok(()),
            false => Err(StorageError::validation(
                "textDecoration",
                "textDecoration must be none or underline or line-through, or an object {line, style?, thickness?, offset?, color?, skipInk?}",
            )),
        };
    };
    if let Some(key) = look.keys().find(|key| !LOOK.contains(&key.as_str())) {
        let field = format!("textDecoration.{key}");
        let near = crate::suggest_among(key, LOOK);
        let hint = near.map_or(String::new(), |near| format!("; did you mean '{near}'?"));
        let message = format!(
            "Unsupported key '{key}'; textDecoration takes {}{hint}",
            LOOK.join(", ")
        );
        let mut error = StorageError::validation(&field, &message);
        error.node_context().suggestion = near.map(Into::into);
        return Err(error);
    }
    let bad = |key: &str, message: &str| {
        Err(StorageError::validation(
            &format!("textDecoration.{key}"),
            message,
        ))
    };
    if !look.get("line").is_some_and(|line| known(line, &LINES)) {
        return bad("line", "line is required: underline, line-through or none. This replaces the decoration of a text style whole");
    }
    if look
        .get("style")
        .is_some_and(|style| !known(style, &STYLES))
    {
        return bad(
            "style",
            "style must be solid, double, dotted, dashed or wavy",
        );
    }
    let most = f64::from(MAX_DECORATION);
    for (key, least) in [("thickness", 0.0), ("offset", -most)] {
        if let Some(v) = look.get(key) {
            let message = format!("{key} is a number of px from {least} to {most}");
            number(v, least, most, key).or_else(|_| bad(key, &message))?;
        }
    }
    if look.get("color").is_some_and(|v| color(v).is_err()) {
        return bad(
            "color",
            "color must be a hex color, a color token or a solid fill style",
        );
    }
    if look.get("skipInk").is_some_and(|v| !v.is_boolean()) {
        return bad("skipInk", "skipInk must be true or false");
    }
    if look["line"] == "line-through" {
        // As in CSS, where they do nothing.
        if look.contains_key("offset") {
            return bad(
                "offset",
                "offset moves an underline; a line-through has none",
            );
        }
        if look.get("skipInk") == Some(&Value::Bool(true)) {
            return bad("skipInk", "Only an underline makes room for ink");
        }
    }
    Ok(())
}
