//! Values as attribute text: the inverse of `super::super::value`.
use crate::text_escape;
use serde_json::Value;

/// A whole attribute value. A list of two or more is written with commas, everything the
/// short forms cannot say as JSON.
pub fn attribute(value: &Value) -> String {
    match value {
        Value::Array(items) if items.len() > 1 && items.iter().all(is_short) => {
            items.iter().map(scalar).collect::<Vec<_>>().join(",")
        }
        _ => scalar(value),
    }
}

/// One value, also as an element of a comma list.
pub fn scalar(value: &Value) -> String {
    if let Some(id) = token_id(value) {
        return format!("${id}");
    }
    match value {
        Value::String(text) if is_bare(text) => text.clone(),
        Value::Number(number) => match number.as_f64() {
            // `24.0` reads better as `24`, which is how the compiler writes it.
            Some(whole) if whole.fract() == 0.0 && whole.abs() < 1e15 => format!("{whole:.0}"),
            _ => number.to_string(),
        },
        _ => text_escape::json(value),
    }
}

/// Values that are not nested JSON: a list of them reads better with commas.
fn is_short(value: &Value) -> bool {
    !matches!(value, Value::Array(_) | Value::Object(_)) || token_id(value).is_some()
}

/// The ID of an exact `{"tokenId":"…"}` reference.
pub fn token_id(value: &Value) -> Option<&str> {
    let object = value.as_object().filter(|o| o.len() == 1)?;
    object.get("tokenId")?.as_str().filter(|id| is_id(id))
}

pub fn is_id(text: &str) -> bool {
    let valid = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    !text.is_empty() && text.bytes().all(valid)
}

/// Strings that stay strings without quotes: `#hex`, keywords (`fill`), percentages.
fn is_bare(text: &str) -> bool {
    let word = |s: &str| s.starts_with(|c: char| c.is_ascii_alphabetic()) && is_id(s);
    match text {
        "true" | "false" | "null" => false,
        _ => {
            word(text)
                || text.strip_prefix('#').is_some_and(is_id)
                || text.strip_suffix('%').is_some_and(is_plain_number)
        }
    }
}

/// Digits with an optional fraction: what `WxH` takes on either side.
pub fn is_plain_number(text: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    match text.split_once('.') {
        Some((whole, fraction)) => digits(whole) && digits(fraction),
        None => digits(text),
    }
}
