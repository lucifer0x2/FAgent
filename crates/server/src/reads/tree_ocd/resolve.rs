//! What a reader works out from the source alone: a node's style and tokens replaced by their
//! values. Storage's resolver has the last word, so any other value it gives is reported.
use crate::reads::path_data;
use fagent_storage::{validate::merge_state_strokes, Font, Node, NodeKind, Snapshot, Style};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The theme a resolved node evaluates in.
pub(super) fn effective(resolved: &Node) -> &str {
    resolved.props["effectiveTheme"]
        .as_str()
        .unwrap_or("default")
}

/// The resolved props of a node that differ from what its line gives, `null` for one the line
/// gives and the node has not. `shown` holds the props on the line; a `properties` filter may
/// have hidden the others.
pub(super) fn unexplained(
    shown: &Map<String, Value>,
    resolved: &Node,
    s: &Snapshot,
    tokens: &BTreeMap<String, Value>,
) -> Map<String, Value> {
    let mut read = values(&resolved.kind, shown, &s.styles, tokens);
    // Not drawn, unless a `responsive=` on the line may change that.
    if shown.get("visible") == Some(&Value::Bool(false)) && !shown.contains_key("responsive") {
        read.insert("opacity".into(), 0.into());
    }
    if let Some(face) = face(&read, &s.fonts) {
        read.insert("fontId".into(), face.into());
    }
    let mut actual = resolved.props.as_object().cloned().unwrap_or_default();
    actual.remove("effectiveTheme");
    // The line says whether it leaves path data out, and shows every reference in it if not.
    read.remove(path_data::KEY);
    actual.remove(path_data::KEY);
    let unset = read.keys().filter(|key| !actual.contains_key(*key));
    let unset: Vec<_> = unset.map(|key| (key.clone(), Value::Null)).collect();
    actual.retain(|key, value| read.get(key) != Some(value));
    actual.extend(unset);
    actual
}

/// Without a `font=` the face is the font with this family, weight and style.
fn face<'a>(read: &Map<String, Value>, fonts: &'a [Font]) -> Option<&'a str> {
    if read.contains_key("fontId") {
        return None;
    }
    let family = read.get("fontFamily")?.as_str()?;
    let weight = read.get("fontWeight").map_or(Some(400.), Value::as_f64)?;
    let style = read
        .get("fontStyle")
        .map_or(Some("normal"), Value::as_str)?;
    let mut faces = fonts.iter().filter(|f| f.family == family);
    let face = faces.find(|f| f64::from(f.weight) == weight && f.style == style)?;
    Some(&face.id)
}

/// The props of a line with its style under them and every reference replaced.
fn values(
    kind: &NodeKind,
    shown: &Map<String, Value>,
    styles: &[Style],
    tokens: &BTreeMap<String, Value>,
) -> Map<String, Value> {
    let style = shown.get("styleId").and_then(Value::as_str);
    let style = style.and_then(|id| styles.iter().find(|s| s.id == id));
    let mut props = match style {
        Some(style) if style.kind == "fill" => {
            Map::from_iter([("fill".to_owned(), style.value.clone())])
        }
        Some(style) if *kind == NodeKind::Text => {
            style.value.as_object().cloned().unwrap_or_default()
        }
        _ => Map::new(),
    };
    props.extend(shown.clone());
    props.remove("styleId");
    let values = props.into_iter();
    let mut values = values
        .map(|(key, value)| (key, literal(&value, styles, tokens)))
        .collect();
    if *kind == NodeKind::Vector {
        merge_state_strokes(&mut values);
    }
    values
}

/// `value` with every token and fill style reference replaced by what it names.
fn literal(value: &Value, styles: &[Style], tokens: &BTreeMap<String, Value>) -> Value {
    let reference = |key: &str| {
        value
            .as_object()
            .filter(|o| o.len() == 1)?
            .get(key)?
            .as_str()
    };
    if let Some(token) = reference("tokenId").and_then(|id| tokens.get(id)) {
        return token.clone();
    }
    let style = reference("styleId").and_then(|id| styles.iter().find(|s| s.id == id));
    if let Some(style) = style {
        return literal(&style.value, styles, tokens);
    }
    match value {
        Value::Object(fields) => fields
            .iter()
            .map(|(key, value)| (key.clone(), literal(value, styles, tokens)))
            .collect(),
        Value::Array(items) => {
            let items = items.iter().map(|item| literal(item, styles, tokens));
            items.collect()
        }
        _ => value.clone(),
    }
}
