//! Tabs on synthetic snapshots, for unit tests. Nothing here has text, so nothing waits for a
//! font.
use super::Tab;
use crate::board::Document;
use serde_json::{json, Value};
use std::{sync::Arc, time::Instant};

pub fn node(id: &str, parent: Option<&str>, kind: &str, props: Value) -> Value {
    json!({"id":id,"parentId":parent,"sortKey":0,"kind":kind,"props":props})
}

/// A tab that has received `nodes` and not looked at them yet.
pub fn tab(nodes: Value) -> Tab {
    named("p", "P", nodes)
}

/// [`tab`] of a project of its own.
pub fn named(project: &str, name: &str, nodes: Value) -> Tab {
    let json = json!({
        "schemaVersion":4,"projectId":project,"slug":"p","name":name,"revision":1,"nodes":nodes,
        "tokens":[],"styles":[],"assets":[],"fonts":[],
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"}
    })
    .to_string();
    let mut tab = Tab::new(project.into(), name.into());
    tab.receive(Arc::new(Document::parse(&json).unwrap()), json);
    tab
}

/// Computes one frame at most.
pub fn step(tab: &mut Tab) {
    tab.run(Instant::now());
}

/// Computes everything.
pub fn load(tab: &mut Tab) {
    while tab.has_work() {
        step(tab);
    }
    assert_eq!(tab.remaining(), 0);
}
