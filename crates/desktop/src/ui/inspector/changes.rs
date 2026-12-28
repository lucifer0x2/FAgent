//! What an instance changes on the nodes of its component, in the words of the other sections.
//! The project holds it as JSON by the nodes' IDs, which says little to most people.
use super::{
    reader::{raw, Reader},
    sheet::{drawn_as, kind, Row},
    value::{words, Shown, Values},
};
use crate::board::{Document, Node};
use serde_json::{Map, Value};

/// What a text says.
const CONTENT: &str = "Content";
/// A longer one gets lines of its own.
const SHORT: usize = 24;

/// First what the instances around `node` change on it, then what it changes `inside` itself, by
/// the path to the node there: texts that only say something else, then a group for every other
/// node, so that no row looks like a part of the group above it.
pub fn changes(
    document: &Document,
    values: Values<'_>,
    node: &Node,
    own: Map<String, Value>,
    inside: &Map<String, Value>,
) -> Vec<Row> {
    let mut rows = changed(document, values, Some(node), own);
    let mut groups = Vec::new();
    for (path, patch) in inside {
        let Some(patch) = patch.as_object() else {
            groups.push(raw(path, patch));
            continue;
        };
        let target = document.node(path);
        let authored = target.and_then(|node| node.props.get("name")?.as_str());
        let kind = target.map(kind);
        let name = authored.or(kind.as_deref()).unwrap_or(path);
        let mut found = changed(document, values, target, patch.clone());
        // A text that only says something else is one row, under the node's name.
        if let [Row::Value { label, .. }
        | Row::Block {
            label: Some(label), ..
        }] = &mut found[..]
        {
            if patch.contains_key("text") {
                *label = name.to_owned();
                rows.append(&mut found);
                continue;
            }
        }
        if !found.is_empty() {
            let kind = target.map_or(String::new(), |node| node.kind.clone());
            let name = name.to_owned();
            groups.push(Row::Node { name, kind });
            groups.append(&mut found);
        }
    }
    rows.append(&mut groups);
    rows
}

fn changed(
    document: &Document,
    values: Values<'_>,
    node: Option<&Node>,
    patch: Map<String, Value>,
) -> Vec<Row> {
    let mut reader = Reader::new(patch, values);
    let before = node.and_then(|node| node.props.get("text")?.as_str());
    let text = reader.take("text", |value| value.as_str().map(str::to_owned));
    let mut rows: Vec<Row> = text.map(|text| content(text, before)).into_iter().collect();
    let sections = reader.sections(document, node.map_or("", |node| drawn_as(document, node)));
    rows.extend(sections.into_iter().flat_map(|section| section.rows));
    rows.extend(reader.props.iter().map(|(key, value)| other(key, value)));
    rows
}

fn content(text: String, before: Option<&str>) -> Row {
    if text.contains('\n') || text.chars().count() > SHORT {
        return Row::block(Some(CONTENT), text);
    }
    let shown = if text.is_empty() { "Empty" } else { &text };
    let before = before.filter(|before| !before.is_empty());
    Row::value(
        CONTENT,
        Shown {
            // The word stands for no text, and a click copies none.
            value: text.is_empty().then(String::new),
            note: before.map(|before| format!("In the component: {before}")),
            ..shown.into()
        },
    )
}

/// What no section has words for: a list or an object only says that it is another one, and a
/// click copies it.
fn other(key: &str, value: &Value) -> Row {
    let label = words(key);
    if !value.is_array() && !value.is_object() {
        return raw(&label, value);
    }
    let shown = Shown {
        value: serde_json::to_string_pretty(value).ok(),
        note: Some("Copies as JSON".into()),
        ..Shown::from("Changed")
    };
    Row::value(&label, shown)
}
