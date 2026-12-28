//! Everything the inspector says about one node, as plain data: only what the project holds,
//! with a place for every authored property. `reader` has the words for them.
use super::{
    changes::changes,
    motion::{motions, Motion},
    reader::{raw, Reader},
    value::{words, Paint, Shown, Values},
};
use crate::board::{Document, Node};
use serde_json::{Map, Value};

/// Longest text one block shows; the rest is reached by copying it.
const MAX_BLOCK: usize = 2_000;

#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    Value {
        label: String,
        value: Shown,
    },
    /// Its label is a small heading: rows about the same paint may follow.
    Paint {
        label: String,
        paint: Paint,
    },
    /// Values one after the other.
    Change {
        label: String,
        steps: Vec<Shown>,
        note: String,
    },
    /// The node inside a component that the rows below are about.
    Node {
        name: String,
        kind: String,
    },
    /// An entry of a path. A click copies its path data.
    Entry {
        label: String,
        paint: Paint,
        data: String,
    },
    /// Text over several lines, under its label when it has one.
    Block {
        label: Option<String>,
        /// More about the text, at the end of the label's line.
        aside: Option<String>,
        text: String,
        /// The whole text when `text` is only its start.
        whole: Option<String>,
    },
}

impl Row {
    pub fn value(label: &str, value: impl Into<Shown>) -> Self {
        Self::Value {
            label: label.into(),
            value: value.into(),
        }
    }

    pub fn block(label: Option<&str>, text: String) -> Self {
        let cut = text.char_indices().nth(MAX_BLOCK).map(|(at, _)| at);
        let (text, whole) = match cut {
            Some(at) => (format!("{}…", &text[..at]), Some(text)),
            None => (text, None),
        };
        Self::Block {
            label: label.map(str::to_owned),
            aside: None,
            text,
            whole,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub title: &'static str,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub name: String,
    /// `Frame`, `Instance`.
    pub kind: String,
    /// What an instance is made from, where the project still has it on a page.
    pub master: Option<Master>,
    /// Layout, image, text and what instances change; none is empty.
    pub sections: Vec<Section>,
    pub motions: Vec<Motion>,
    /// Authored properties no other part shows.
    pub more: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Master {
    pub id: String,
    pub name: String,
}

/// `theme` is the one in effect at the node. `None` when the document has no such node.
pub fn sheet(document: &Document, id: &str, theme: &str) -> Option<Sheet> {
    let node = document.node(id)?;
    let values = Values {
        registry: document.registry(),
        theme,
    };
    let overridden = overridden(document, id);
    let mut reader = Reader::new(effective(document, node, &overridden), values);
    let name = reader.take("name", |value| value.as_str().map(str::to_owned));
    let motions = reader.props.get("animations").and_then(|value| {
        let motions = motions(value, &reader.props, document, values)?;
        (!motions.is_empty()).then_some(motions)
    });
    if motions.is_some() {
        reader.props.remove("animations");
    }
    let master = (node.kind == "instance").then(|| master(document, &mut reader.props));
    let mut sections = reader.sections(document, drawn_as(document, node));
    let own = reader.take("overrides", |value| value.as_object().cloned());
    let inside = inside(document, id, own.unwrap_or_default());
    sections.push(Section {
        title: "Changed from the component",
        rows: changes(document, values, node, overridden, &inside),
    });
    sections.retain(|section| !section.rows.is_empty());
    Some(Sheet {
        name: name.unwrap_or_else(|| node.id.clone()),
        kind: kind(node),
        master: master.flatten(),
        sections,
        motions: motions.unwrap_or_default(),
        more: reader
            .props
            .iter()
            .map(|(key, value)| raw(key, value))
            .collect(),
    })
}

pub fn kind(node: &Node) -> String {
    match node.kind.as_str() {
        "frame" | "vector" if node.props.contains_key("component") => "Component".into(),
        kind => words(kind),
    }
}

/// The kind whose words a node's properties take: an instance of an icon has a stroke as the
/// icon has, not one around a box.
pub fn drawn_as<'a>(document: &'a Document, node: &'a Node) -> &'a str {
    let master = node.props.get("componentId").and_then(Value::as_str);
    let master = master.and_then(|id| document.node(id));
    &master.unwrap_or(node).kind
}

/// Takes `componentId` when it leads somewhere.
fn master(document: &Document, props: &mut Map<String, Value>) -> Option<Master> {
    let master = document.node(props.get("componentId")?.as_str()?)?;
    document.locate(&master.id)?;
    props.remove("componentId");
    // A component has a name of its own, which its frame may lack.
    let own = master.props.get("name");
    let name = own.or_else(|| master.props.get("component")?.get("name"));
    Some(Master {
        id: master.id.clone(),
        name: name.and_then(Value::as_str).unwrap_or(&master.id).into(),
    })
}

/// The instances around a virtual child that change something, the innermost first: their
/// overrides, and the path from there to the child. An override key is such a path
/// (`button/label`).
fn around<'a>(
    document: &'a Document,
    id: &'a str,
) -> impl Iterator<Item = (&'a Map<String, Value>, &'a str)> {
    id.rmatch_indices('/').filter_map(move |(at, _)| {
        let overrides = document.node(&id[..at])?.props.get("overrides")?;
        Some((overrides.as_object()?, &id[at + 1..]))
    })
}

/// What the instances around a virtual child change on it. Of two that change the same property,
/// the outer one wins.
fn overridden(document: &Document, id: &str) -> Map<String, Value> {
    let patches = around(document, id);
    let patches = patches.filter_map(|(overrides, path)| overrides.get(path)?.as_object());
    onto(patches.cloned().collect(), merge)
}

/// `patches`, the innermost first, as one. Expansion takes an outer patch into the one inside of
/// it before that is applied, which is not the same as one after the other where a list of
/// strokes is replaced.
fn onto(
    patches: Vec<Map<String, Value>>,
    patch: impl Fn(&mut Map<String, Value>, &Map<String, Value>),
) -> Map<String, Value> {
    let outside_in = patches.into_iter().rev();
    let all = outside_in.reduce(|outer, mut inner| {
        patch(&mut inner, &outer);
        inner
    });
    all.unwrap_or_default()
}

/// What an instance changes on the nodes of its component: its `own` overrides under those that
/// the instances around it have for the same nodes.
fn inside(document: &Document, id: &str, own: Map<String, Value>) -> Map<String, Value> {
    let mut all = vec![own];
    all.extend(around(document, id).map(|(overrides, path)| {
        let below = |key: &str| Some(key.strip_prefix(path)?.strip_prefix('/')?.to_owned());
        let patches = overrides.iter();
        let patches = patches.filter_map(|(key, patch)| Some((below(key)?, patch.clone())));
        patches.collect()
    }));
    onto(all, |inner, outer| {
        for (key, patch) in outer {
            patch_one(inner, key, patch);
        }
    })
}

/// Patches `props` as expansion does: a stroke and a layout key by key, states one by one, and
/// the rest is replaced.
fn merge(props: &mut Map<String, Value>, patch: &Map<String, Value>) {
    for (key, value) in patch {
        let base = props.get_mut(key).and_then(Value::as_object_mut);
        match (key.as_str(), base, value) {
            ("stroke" | "layout", Some(base), Value::Object(patch)) => base.extend(patch.clone()),
            ("states", Some(states), Value::Object(patches)) => {
                for (state, patch) in patches {
                    patch_one(states, state, patch);
                }
            }
            _ => {
                props.insert(key.clone(), value.clone());
            }
        }
    }
}

/// Patches the properties that `all` has under `key`, or adds them.
fn patch_one(all: &mut Map<String, Value>, key: &str, patch: &Value) {
    match (all.get_mut(key).and_then(Value::as_object_mut), patch) {
        (Some(props), Value::Object(patch)) => merge(props, patch),
        _ => {
            all.insert(key.to_owned(), patch.clone());
        }
    }
}

/// The node's own properties over its style's, under the overrides of its instances.
fn effective(
    document: &Document,
    node: &Node,
    overridden: &Map<String, Value>,
) -> Map<String, Value> {
    let mut props = node.props.clone();
    merge(&mut props, overridden);
    let id = props.get("styleId").and_then(Value::as_str);
    let Some(style) = id.and_then(|id| document.registry().style(id)) else {
        return props;
    };
    match (style.kind.as_str(), &style.value) {
        ("text", Value::Object(styled)) => {
            for (key, value) in styled {
                props.entry(key.clone()).or_insert_with(|| value.clone());
            }
        }
        ("fill", _) if !props.contains_key("fill") => {
            let id = props.remove("styleId").unwrap_or_default();
            props.insert("fill".into(), serde_json::json!({"styleId":id}));
        }
        _ => {}
    }
    props
}

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;
