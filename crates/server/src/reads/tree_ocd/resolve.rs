//! What a reader works out from the source alone: a node's style and tokens replaced by their
//! values. Storage's resolver has the last word, so any other value it gives is reported.
use fagent_storage::{Node, NodeKind, Style};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The theme a resolved node evaluates in.
pub(super) fn effective(resolved: &Node) -> &str {
    resolved.props["effectiveTheme"]
        .as_str()
        .unwrap_or("default")
}

/// The resolved props of a node that differ from what its line shows; `shown` holds the
/// props on the line.
pub(super) fn unexplained(
    shown: &Map<String, Value>,
    resolved: &Node,
    styles: &[Style],
    tokens: &BTreeMap<String, Value>,
) -> Map<String, Value> {
    let hidden = shown.get("visible") == Some(&Value::Bool(false));
    let shown = values(&resolved.kind, shown, styles, tokens);
    let mut actual = resolved.props.as_object().cloned().unwrap_or_default();
    actual.remove("effectiveTheme");
    // `visible=false` already says that the node is not drawn.
    if hidden {
        actual.remove("opacity");
    }
    // Without a `font=` the face is the item of `fonts` with this family, weight and style.
    if !shown.contains_key("fontId") && shown.contains_key("fontFamily") {
        actual.remove("fontId");
    }
    actual.retain(|key, value| shown.get(key) != Some(value));
    actual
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
    values
        .map(|(key, value)| (key, literal(&value, styles, tokens)))
        .collect()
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
