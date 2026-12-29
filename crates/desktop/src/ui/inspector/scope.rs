//! The theme in effect at a node, read from the project alone: a frame without a scene, because it
//! is not computed yet or cannot be, has a theme all the same.
use crate::board::{Document, Node};
use fagent_storage::slots::{is_slot, slot_master};
use serde_json::Value;

/// The nearest theme around the node `id`, as `scene-input` resolves it (`docs/RESOLUTION.md`).
pub fn theme<'a>(document: &'a Document, id: &'a str) -> &'a str {
    nearest(document, id).unwrap_or("default")
}

fn nearest<'a>(document: &'a Document, id: &'a str) -> Option<&'a str> {
    let above = |id: &'a str| id.rsplit_once('/').map(|(instance, _)| instance);
    let mut node = document.node(id)?;
    // The instance whose component the walk is in.
    let mut instance = above(id);
    // Bounded by the node count, in case a parent chain loops.
    for _ in 0..=document.view().len() {
        if let Some(theme) = own(document, node) {
            return Some(theme);
        }
        let parent = document.node(node.parent_id()?)?;
        node = match instance {
            // From the component's frame on it goes on at the instance.
            Some(id) if component(document.node(id)?) == Some(parent.id()) => {
                instance = above(id);
                document.node(id)?
            }
            Some(_) => parent,
            None => match slot(document, node, parent) {
                Some(slot) => {
                    instance = Some(parent.id());
                    slot
                }
                None => parent,
            },
        };
    }
    None
}

/// An instance has the theme of its component when it names none.
fn own<'a>(document: &'a Document, node: Node<'a>) -> Option<&'a str> {
    let theme = |node: Node<'a>| node.props().get("theme").and_then(Value::as_str);
    theme(node).or_else(|| theme(document.node(component(node)?)?))
}

fn component(node: Node<'_>) -> Option<&str> {
    let component = node.props().get("componentId").and_then(Value::as_str);
    component.filter(|_| node.kind() == "instance")
}

/// The slot of the component that a child of an `instance` is placed in.
fn slot<'a>(document: &'a Document, child: Node<'a>, instance: Node<'a>) -> Option<Node<'a>> {
    let component = component(instance)?;
    let slot = child.props().get("slotId")?.as_str()?;
    let node = |id: &str| document.view().node(id);
    let placed = is_slot(node(slot)?) && slot_master(node, slot) == Some(component);
    document.node(slot).filter(|_| placed)
}

#[cfg(test)]
mod tests {
    use super::theme;
    use crate::{
        board::Document,
        tab::{fixture, Tab},
    };
    use serde_json::{json, Value};
    use std::sync::Arc;

    /// A frame with instances under every kind of scope: a component with a theme of its own and
    /// one without, themes on parts of them, an instance in an instance, and a slot.
    fn tab() -> Tab {
        let node = |id: &str, parent: &str, kind: &str, mut props: Value| {
            if !matches!(kind, "page" | "text") {
                props["width"] = json!(40);
                props["height"] = json!(30);
            }
            let parent = (!parent.is_empty()).then_some(parent);
            fixture::node(id, parent, kind, props)
        };
        let rect = |id: &str, parent: &str| node(id, parent, "rectangle", json!({}));
        let nodes = json!([
            node("home", "", "page", json!({})),
            node("screen", "home", "frame", json!({"theme":"dark"})),
            rect("plain", "screen"),
            node("day", "screen", "frame", json!({"theme":"default"})),
            node("in-day", "day", "instance", json!({"componentId":"bare"})),
            node(
                "in-dark",
                "screen",
                "instance",
                json!({"componentId":"bare"})
            ),
            node(
                "own",
                "screen",
                "instance",
                json!({"componentId":"dim","theme":"dark"})
            ),
            node("dimmed", "screen", "instance", json!({"componentId":"dim"})),
            node(
                "nested",
                "screen",
                "instance",
                json!({"componentId":"outer"})
            ),
            node("filled", "day", "instance", json!({"componentId":"shell"})),
            node("content", "filled", "frame", json!({"slotId":"body"})),
            rect("deep-content", "content"),
            node("parts", "", "page", json!({})),
            node(
                "bare",
                "parts",
                "frame",
                json!({"component":{"name":"Bare"}})
            ),
            rect("leaf", "bare"),
            node("night", "bare", "frame", json!({"theme":"dark"})),
            rect("moon", "night"),
            node(
                "dim",
                "parts",
                "frame",
                json!({"component":{"name":"Dim"},"theme":"dim"})
            ),
            rect("lamp", "dim"),
            node(
                "outer",
                "parts",
                "frame",
                json!({"component":{"name":"Outer"}})
            ),
            node("shade", "outer", "frame", json!({"theme":"dim"})),
            node("inner", "shade", "instance", json!({"componentId":"bare"})),
            node(
                "shell",
                "parts",
                "frame",
                json!({"component":{"name":"Shell"}})
            ),
            node("wall", "shell", "frame", json!({"theme":"dim"})),
            node("body", "wall", "frame", json!({"slot":true})),
        ]);
        let snapshot = fixture::snapshot("p", "P", 1, nodes);
        let mut snapshot: Value = serde_json::from_str(&snapshot).unwrap();
        snapshot["tokens"] = json!([{"id":"ink","name":"Ink","type":"color",
            "value":{"default":"#111111","themes":{"dark":"#eeeeee","dim":"#888888"}}}]);
        let mut tab = Tab::new("p".into(), "P".into());
        tab.receive(Arc::new(Document::parse(&snapshot.to_string()).unwrap()));
        fixture::load(&mut tab);
        tab
    }

    #[test]
    fn every_node_has_the_theme_its_scene_would_have() {
        let tab = tab();
        assert_eq!(tab.frame_error("screen"), None);
        let nodes = &tab.model.frame("screen").unwrap().scene.nodes;
        let document = tab.document().unwrap();
        let mut seen = Vec::new();
        for node in nodes {
            assert_eq!(
                theme(document, &node.id),
                node.effective_theme,
                "{}",
                node.id
            );
            seen.push((node.id.as_str(), node.effective_theme.as_str()));
        }
        for expected in [
            ("in-day/leaf", "default"),
            ("in-dark/leaf", "dark"),
            ("in-day/moon", "dark"),
            ("own/lamp", "dark"),
            ("dimmed/lamp", "dim"),
            ("nested/inner/leaf", "dim"),
            ("deep-content", "dim"),
        ] {
            assert!(seen.contains(&expected), "{expected:?} in {seen:?}");
        }
        assert_eq!(theme(document, "gone"), "default");
    }

    #[test]
    fn parents_that_loop_have_no_theme() {
        let node = |id: &str, parent: &str| fixture::node(id, Some(parent), "frame", json!({}));
        let nodes = json!([node("a", "b"), node("b", "a")]);
        let document = fixture::document(json!({ "nodes": nodes }));
        assert_eq!(theme(&document, "a"), "default");
    }
}
