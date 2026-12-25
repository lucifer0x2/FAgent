//! What a rejected batch tells: its first failure, then the others it carries.
use super::scenario::base;
use super::*;
use fagent_node_memory::Operation;
use fagent_scene_input::NodeKind;

/// The operation index and message of the first failure, then of the others.
pub fn failures(prefix: &[Operation], ops: &[Operation]) -> Vec<(Option<usize>, String)> {
    let mut state = base(prefix);
    let before = observe(&state);
    let mut first = state.apply(ops).expect_err("rejected");
    assert_unchanged(&state, &before);
    let others = first.node.as_mut().map(|n| std::mem::take(&mut n.others));
    std::iter::once(first)
        .chain(others.unwrap_or_default())
        .map(|e| (e.op_index, e.message))
        .collect()
}

pub fn rect(id: &str, parent: &str, props: Value) -> Operation {
    create(id, NodeKind::Rectangle, parent, props)
}

/// An instance of `m1` with `overrides`, and more `props`.
pub fn instance(id: &str, overrides: Value, mut props: Value) -> Operation {
    props["componentId"] = json!("m1");
    props["overrides"] = overrides;
    create(id, NodeKind::Instance, "f1", props)
}
