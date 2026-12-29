//! Sequences an agent writes when it rearranges a design, each with the mistakes that decide
//! what becomes of the rest: content moved into a new frame before the old one is deleted, IDs
//! taken again after a delete, notes on nodes that a master shows through nested instances.
//! Their operations stand in a batch in this order, others between them.
use super::ops::*;
use super::{text, Rng};
use fagent_node_memory::Operation;
use fagent_scene_input::{Node, NodeKind, Snapshot};
use serde_json::json;

/// `small()` has no instance inside a master: `mi` shows `m1` in every instance of `m2`.
pub fn nested() -> Operation {
    create("mi", NodeKind::Instance, "m2", json!({"componentId": "m1"}))
}

pub fn note(id: &str, node: &str, text: &str) -> Operation {
    Operation::CreateNote {
        id: id.into(),
        node_id: node.into(),
        text: text.into(),
        author: None,
    }
}

fn some<'a, T>(rng: &mut Rng, list: &'a [T]) -> Option<&'a T> {
    (!list.is_empty()).then(|| &list[rng.below(list.len())])
}

/// A sequence over `current`; `n` keeps its IDs apart from those of others.
pub fn restructure(rng: &mut Rng, current: &Snapshot, n: usize) -> Vec<Operation> {
    let ops = match rng.chance(65) {
        true => moved(rng, current, n),
        false => shown(rng, current, n),
    };
    // Any of them may be missing.
    ops.into_iter().filter(|_| rng.chance(85)).collect()
}

/// Moves a node with children away from its parent, deletes that and goes on with the rest.
fn moved(rng: &mut Rng, current: &Snapshot, n: usize) -> Vec<Operation> {
    let children = |id: &str| -> Vec<&Node> {
        let children = current.nodes.iter();
        let children = children.filter(|c| c.parent_id.as_deref() == Some(id));
        children.collect()
    };
    let cards: Vec<&Node> = (current.nodes.iter())
        .filter(|node| node.parent_id.is_some() && !children(&node.id).is_empty())
        .collect();
    let Some(card) = some(rng, &cards) else {
        return Vec::new();
    };
    let old = card.parent_id.as_deref().expect("a parent");
    let below = children(&card.id);
    let child = &some(rng, &below).expect("a child").id;
    let frame = format!("s{n}");
    let opacity = 1 + usize::from(rng.chance(40));
    let props = json!({"width": 10, "height": 10, "opacity": opacity});
    let index = rng.chance(25).then_some(99);
    let mut ops = vec![
        create(&frame, NodeKind::Frame, "p1", props),
        reparent_at(&card.id, &frame, index),
        delete(old),
    ];
    let notes: Vec<&String> = current.notes.iter().map(|note| &note.id).collect();
    let taken = some(rng, &notes).map_or("n0", |id| id.as_str());
    for _ in 0..2 + rng.below(4) {
        let bad = 1 + usize::from(rng.chance(20));
        ops.push(match rng.below(10) {
            0 | 1 => update(child, json!({"name": "Moved", "opacity": bad}), true),
            2 => create(
                &format!("s{n}r"),
                NodeKind::Rectangle,
                &card.id,
                json!({"opacity": bad}),
            ),
            3 => create(child, NodeKind::Text, "f2", text("T")),
            4 => note(taken, child, "hi"),
            5 => note(taken, "t2", "hi"),
            6 => create(taken, NodeKind::Rectangle, "f2", json!({})),
            7 => Operation::UpdateNote {
                id: taken.into(),
                text: Some("hi".into()),
                resolved: None,
                node_id: rng.chance(50).then(|| child.clone()),
            },
            8 => reparent(child, "f2"),
            _ => delete(&card.id),
        });
    }
    ops
}

/// A node in a master, and notes on it as instances show it, up to three of them deep.
fn shown(rng: &mut Rng, current: &Snapshot, n: usize) -> Vec<Operation> {
    let node = |id: &str| current.nodes.iter().find(|node| node.id == id);
    let within = |id: &str, master: &str| {
        let mut above = node(id);
        while let Some(at) = above.filter(|at| at.id != master) {
            above = at.parent_id.as_deref().and_then(node);
        }
        above.is_some()
    };
    let instances: Vec<&Node> = (current.nodes.iter())
        .filter(|node| node.kind == NodeKind::Instance)
        .collect();
    let Some(mut instance) = some(rng, &instances).copied() else {
        return Vec::new();
    };
    let mut path = instance.id.clone();
    let mut master = instance.props["componentId"].as_str().unwrap_or("m1");
    for _ in 0..2 {
        let inner: Vec<&Node> = (instances.iter().copied())
            .filter(|inner| within(&inner.id, master))
            .collect();
        let Some(next) = some(rng, &inner) else { break };
        instance = next;
        path = format!("{path}/{}", instance.id);
        master = instance.props["componentId"].as_str().unwrap_or("m1");
    }
    let id = format!("s{n}v");
    let opacity = 1 + usize::from(rng.chance(60));
    let shown = format!("{path}/{id}");
    vec![
        create(
            &id,
            NodeKind::Rectangle,
            master,
            json!({ "opacity": opacity }),
        ),
        note(&format!("s{n}n"), &shown, "hi"),
        Operation::UpdateNote {
            id: format!("s{n}n"),
            text: Some(["hi", ""][usize::from(rng.chance(20))].into()),
            resolved: None,
            node_id: rng.chance(50).then_some(shown),
        },
    ]
}
