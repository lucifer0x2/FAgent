//! `@token` and `@style` lines.
use super::attrs::attributes;
use super::check::{last_operation, same};
use super::value;
use crate::text_escape;
use fagent_storage::{Style, Token};
use serde_json::{json, Map, Value};

/// `@token id value [theme=value] [type=] [name=]`, or `None` when no line compiles to this
/// token (a theme called `name` or `type`).
pub fn token(token: &Token) -> Option<String> {
    let envelope = token
        .value
        .as_object()
        .filter(|o| !o.contains_key("aliasId"));
    let default = envelope.map_or(Some(&token.value), |o| o.get("default"))?;
    let mut line = vec!["@token".to_owned(), token.id.clone(), branch(default)?];
    let themes = envelope
        .and_then(|o| o.get("themes"))
        .and_then(Value::as_object);
    for (theme, value) in themes.into_iter().flatten() {
        line.push(format!("{theme}={}", branch(value)?));
    }
    let inferred = match default {
        Value::String(text) if text.starts_with('#') => "color",
        Value::Number(_) => "dimension",
        _ => "",
    };
    if token.token_type != inferred {
        line.push(format!("type={}", token.token_type));
    }
    named(&mut line, &token.id, &token.name);
    checked(line, "token", &json!(token))
}

/// `@style id [name=] {attr}`, or `None` when no line compiles to this style (a text style
/// that sets only `fill` would read back as a fill style).
pub fn style(style: &Style) -> Option<String> {
    let mut line = vec!["@style".to_owned(), style.id.clone()];
    named(&mut line, &style.id, &style.name);
    let fill = Map::from_iter([("fill".to_owned(), style.value.clone())]);
    let props = match style.kind.as_str() {
        "fill" => &fill,
        _ => style.value.as_object()?,
    };
    line.extend(attributes(props, ""));
    checked(line, "style", &json!(style))
}

/// A literal, or `$id` for an alias.
fn branch(value: &Value) -> Option<String> {
    match value {
        Value::Object(alias) => {
            let id = alias
                .get("aliasId")?
                .as_str()
                .filter(|id| value::is_id(id))?;
            Some(format!("${id}"))
        }
        _ => Some(value::scalar(value)),
    }
}

/// The name, unless it is the ID, which is what a line without `name=` means.
fn named(line: &mut Vec<String>, id: &str, name: &str) {
    if name != id {
        line.push(format!("name={}", text_escape::json(&name.into())));
    }
}

fn checked(line: Vec<String>, field: &str, expected: &Value) -> Option<String> {
    let line = line.join(" ");
    let written = last_operation(&line)?;
    same(&written[field], expected).then_some(line)
}
