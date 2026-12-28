//! Attribute key names: OCD shorthands and the catalog keys they write, which keys keep bare
//! values as strings, and the unknown-key error with the most likely intended key.
use super::error::OcdError;
use super::lexer::Token;
use fagent_storage::{prop_spec, suggest_among, suggest_prop};

const RENAMES: [(&str, &str); 6] = [
    ("w", "width"),
    ("h", "height"),
    ("r", "radius"),
    ("font", "fontId"),
    ("family", "fontFamily"),
    ("weight", "fontWeight"),
];
/// Shorthands for one field of `layout`.
const LAYOUT: [(&str, &str); 4] = [
    ("p", "padding"),
    ("gap", "gap"),
    ("align", "align"),
    ("justify", "justify"),
];
/// Keys whose bare value stays a string even when it looks like a number.
const LITERAL: [&str; 12] = [
    "text",
    "name",
    "theme",
    "fontId",
    "fontFamily",
    "styleId",
    "assetId",
    "componentId",
    "flowStart",
    "slotId",
    // `path=M0,0h5`: commas belong to the path.
    "path",
    // The name of a file.
    "svg",
];
/// Names authors try for OCD shorthands; catalog aliases are covered by `suggest_prop`.
const ALIASES: [(&str, &str); 4] = [
    ("padding", "p"),
    ("spacing", "gap"),
    ("alignItems", "align"),
    ("justifyContent", "justify"),
];

/// The catalog key an attribute key writes, or `None` when it is unknown. `svg` is in no
/// catalog: `vector::input` replaces it before the operations are stored.
pub fn effective_key(key: &str) -> Option<&'static str> {
    if let Some((_, to)) = RENAMES.iter().find(|(from, _)| *from == key) {
        return Some(to);
    }
    if LAYOUT.iter().any(|(from, _)| *from == key) {
        return Some("layout");
    }
    match key {
        "size" => Some("fontSize"),
        "svg" => Some("svg"),
        _ => prop_spec(key).map(|spec| spec.key),
    }
}

/// The shortest attribute key that writes the whole catalog key `key` (`w` for `width`).
pub fn short_key(key: &str) -> &str {
    let short = RENAMES.iter().find(|(_, to)| *to == key);
    short.map_or(key, |(from, _)| from)
}

/// The `layout` field a layout shorthand writes.
pub fn layout_field(key: &str) -> Option<&'static str> {
    LAYOUT
        .iter()
        .find(|(from, _)| *from == key)
        .map(|(_, to)| *to)
}

pub fn is_literal(key: &str) -> bool {
    LITERAL.contains(&key)
}

pub fn unknown(key: &Token) -> OcdError {
    let k = key.text.as_str();
    let alias = ALIASES
        .iter()
        .find(|(from, _)| from.eq_ignore_ascii_case(k))
        .map(|(_, to)| *to);
    // A misspelled shorthand; the one-letter ones are near anything short.
    let shorthands = RENAMES.iter().chain(&LAYOUT).map(|(from, _)| *from);
    let shorthands = shorthands.chain(["size"]).filter(|name| name.len() > 1);
    let near = suggest_prop(k).or_else(|| suggest_among(k, shorthands));
    key.error(format!("Unknown key `{k}`"))
        .suggest(alias.or(near))
}
