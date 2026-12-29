//! What the `repeat`s of a root frame make to paint, and what they cannot repeat, checked on the result of a
//! batch with its instances expanded, as a scene draws it, so that overrides and components count.
use crate::effect_catalog::effect_spec;
use crate::{error::*, Node};
use fagent_layout::MAX_COPIED_NODES;
use serde_json::Value;
use std::collections::HashMap;

/// The key of [`super::reference_keys`] that every node has which repeats itself or a part of its component.
pub(super) const KEY: &str = "repeat";

/// Whether `props` repeat their node, or override that of another one.
pub(super) fn has_repeat(props: &Value) -> bool {
    let overrides = props.get("overrides").and_then(Value::as_object);
    let mut patches = overrides.into_iter().flat_map(|all| all.values());
    count(props) > 1 || patches.any(|patch| count(patch) > 1)
}

/// How many times a node with `props` is painted.
fn count(props: &Value) -> usize {
    let count = props
        .get("repeat")
        .and_then(|repeat| repeat["count"].as_f64());
    count.map_or(1, |count| count.max(1.0) as usize)
}

/// Checks `nodes`, one root frame's with their instances expanded, parents before children.
pub(super) fn check(nodes: &[Node]) -> Result<()> {
    if !nodes.iter().any(|n| count(&n.props) > 1) {
        return Ok(());
    }
    // How often each node is painted, and the innermost node around it that repeats it.
    let mut times: HashMap<&str, (usize, Option<&Node>)> = HashMap::new();
    // By the outermost node that repeats them, the copies in it.
    let mut most: Option<(&Node, usize)> = None;
    let mut copied = 0_usize;
    for n in nodes {
        let parent = n.parent_id.as_deref();
        let around = parent.and_then(|id| times.get(id)).copied();
        let (outer, by) = around.unwrap_or((1, None));
        let own = count(&n.props);
        let all = outer.saturating_mul(own);
        let by = if own > 1 { Some(n) } else { by };
        times.insert(&n.id, (all, by));
        let Some(by) = by else { continue };
        copied = copied.saturating_add(all - 1);
        if most.is_none_or(|(_, before)| all > before) {
            most = Some((by, all));
        }
        if shows_behind(&n.props) {
            let what = match by.id == n.id {
                true => "it".to_owned(),
                false => format!("`{}` in it", n.id),
            };
            let message = format!("{what} shows what is behind it (backdrop effect), which is something else behind every copy; take that effect away, or place the copies as nodes");
            return Err(on(by, &message));
        }
    }
    match most {
        Some((by, _)) if copied > MAX_COPIED_NODES => {
            let message = format!("The repeats of this root frame paint {copied} nodes more than it has, and {MAX_COPIED_NODES} are the most: every node in a repeated one counts, times the repeats around it. Lower a count, or repeat something with fewer nodes, such as one vector");
            Err(on(by, &message))
        }
        _ => Ok(()),
    }
}

fn on(n: &Node, message: &str) -> StorageError {
    StorageError::validation("repeat", message).on_node(&n.id, n.kind.as_str())
}

/// Whether a node with `props` has an effect on what is behind it, at rest or in a state.
fn shows_behind(props: &Value) -> bool {
    let states = props.get("states").and_then(Value::as_object);
    let states = states.into_iter().flat_map(|states| states.values());
    let lists = std::iter::once(props).chain(states);
    let mut effects = lists.flat_map(|of| of.get("effects")?.as_array()).flatten();
    effects.any(|effect| {
        let spec = effect["type"].as_str().and_then(effect_spec);
        spec.is_some_and(|spec| spec.boxes)
    })
}
