//! One node as a line, without its indentation. The ID is always written, and so is every
//! prop: nothing is left to the defaults the compiler writes for a new node.
use super::super::defaults::{self, Parent};
use super::attrs::{attributes, quoted};
use super::{check, value};
use crate::text_escape;
use fagent_storage::{Node, NodeKind};
use serde_json::{Map, Value};

/// `node` as a line under `parent`. `shown` holds the props to print: the node's own, or the
/// part a `properties` filter keeps. `index` is its place among the siblings of the source so
/// far, unless it comes last. `None` when no line compiles back to them.
pub fn node(
    node: &Node,
    shown: &Map<String, Value>,
    parent: Option<&Node>,
    index: Option<usize>,
) -> Option<String> {
    #[cfg(test)]
    if super::UNSAYABLE.with_borrow(|ids| ids.contains(&node.id)) {
        return None;
    }
    let complete = node
        .props
        .as_object()
        .is_some_and(|p| p.len() == shown.len());
    let mut first: Vec<_> = index.map(|at| format!("index={at}")).into_iter().collect();
    if node.kind == NodeKind::Text && complete {
        first.extend(unset_sizes(shown, parent));
    }
    // A filtered read hides sizes, so the compiler's defaults say nothing about it.
    let context = parent.filter(|_| complete);
    [short(node, shown, &first), plain(node, shown, &first)]
        .into_iter()
        .flatten()
        .find(|line| check::reads_back(node, shown, context, index, line))
}

/// The sizes the design leaves unset where the compiler would write a default: `w=null`
/// keeps it out and tells the reader that no size is authored.
fn unset_sizes(shown: &Map<String, Value>, parent: Option<&Node>) -> Vec<String> {
    let parent = parent.filter(|p| p.kind != NodeKind::Instance);
    let layout = parent.and_then(|p| p.props.as_object()).map(Parent::of);
    let (width, height) = defaults::text_size(layout.as_ref());
    [("width", "w=null", width), ("height", "h=null", height)]
        .into_iter()
        .filter(|(key, _, default)| default.is_some() && !shown.contains_key(*key))
        .map(|(_, attribute, _)| attribute.to_owned())
        .collect()
}

/// `first` holds the attributes that are no prop: a place and sizes to leave unset.
fn short(node: &Node, shown: &Map<String, Value>, first: &[String]) -> Option<String> {
    let mut rest = shown.clone();
    let component = component_name(&node.kind, shown);
    if component.is_some() {
        rest.remove("component");
    }
    let mut line = head(node, &mut rest, component.is_some())?;
    if let Some(name) = component.filter(|name| *name != node.id) {
        line.push(format!("name={}", text_escape::json(&name.into())));
    }
    if let Some(style) = rest.get("styleId").and_then(Value::as_str) {
        line.push(format!(".{style}"));
        rest.remove("styleId");
    }
    // The trailing string is a text node's text and any other node's name.
    let key = match node.kind {
        NodeKind::Text => "text",
        _ => "name",
    };
    let trailing = match rest.get(key) {
        Some(Value::String(_)) => rest.remove(key),
        _ => None,
    };
    line.extend_from_slice(first);
    line.extend(attributes(&rest, ""));
    line.extend(trailing.as_ref().map(quoted));
    Some(line.join(" "))
}

/// `kind#id props={json}`: every prop as stored.
fn plain(node: &Node, shown: &Map<String, Value>, first: &[String]) -> Option<String> {
    let mut rest = shown.clone();
    let mut line = head(node, &mut rest, false)?;
    line.extend_from_slice(first);
    if !rest.is_empty() {
        line.push(format!("props={}", text_escape::json(&Value::Object(rest))));
    }
    Some(line.join(" "))
}

/// `kind#id`, and the component of an instance, which is taken out of `rest`. `master` picks the
/// kind that writes `component`.
fn head(node: &Node, rest: &mut Map<String, Value>, master: bool) -> Option<Vec<String>> {
    let kind = match node.kind {
        NodeKind::Page => "page",
        NodeKind::Frame if master => "comp",
        NodeKind::Frame => "frame",
        NodeKind::Group => "group",
        NodeKind::Rectangle => "rect",
        NodeKind::Text => "text",
        NodeKind::Image => "image",
        NodeKind::Instance => "use",
        NodeKind::Vector if master => "icon",
        NodeKind::Vector => "vector",
    };
    let mut line = vec![format!("{kind}#{}", node.id)];
    if node.kind == NodeKind::Instance {
        let component = rest.remove("componentId")?;
        line.push(component.as_str().filter(|id| value::is_id(id))?.to_owned());
    }
    Some(line)
}

/// The name of a component frame or vector whose `component` is exactly `{name}`.
fn component_name<'a>(kind: &NodeKind, shown: &'a Map<String, Value>) -> Option<&'a str> {
    let component = shown
        .get("component")
        .filter(|_| matches!(kind, NodeKind::Frame | NodeKind::Vector))?;
    let fields = component.as_object().filter(|o| o.len() == 1)?;
    fields.get("name")?.as_str()
}
