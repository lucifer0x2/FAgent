//! Tabs on synthetic snapshots, for unit tests.
use super::Tab;
use crate::board::{Document, ResourceKind};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Instant};

/// The font of [`with_text`].
pub const FONT: &str = "noto";
static FONT_BYTES: &[u8] = include_bytes!("../../../../renderer/fonts/NotoSans.ttf");

pub fn node(id: &str, parent: Option<&str>, kind: &str, props: Value) -> Value {
    json!({"id":id,"parentId":parent,"sortKey":0,"kind":kind,"props":props})
}

/// A tab that has received `nodes` and not looked at them yet. Nothing in them is text, so
/// nothing waits for a font.
pub fn tab(nodes: Value) -> Tab {
    named("p", "P", nodes)
}

/// [`tab`] of a project of its own.
pub fn named(project: &str, name: &str, nodes: Value) -> Tab {
    received(project, name, nodes, json!([]))
}

/// A computed tab whose texts use [`FONT`].
pub fn with_text(nodes: Value) -> Tab {
    let hash = Sha256::digest(FONT_BYTES);
    let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    let mut tab = received(
        "p",
        "P",
        nodes,
        json!([{"id":FONT,"family":"Noto Sans","weight":400,"style":"normal","assetId":null,
            "bundledId":FONT,"contentHash":hash,"license":"OFL","status":"ready"}]),
    );
    while tab.has_work() {
        step(&mut tab);
        for resource in tab.take_requests() {
            assert_eq!(resource.kind, ResourceKind::Font);
            tab.font(resource, Some(FONT_BYTES));
        }
    }
    assert_eq!(tab.remaining(), 0);
    tab
}

fn received(project: &str, name: &str, nodes: Value, fonts: Value) -> Tab {
    let mut tab = Tab::new(project.into(), name.into());
    receive(&mut tab, 1, nodes, fonts);
    tab
}

/// The tab receives `nodes` as a later revision of its project, without text.
pub fn edit(tab: &mut Tab, revision: u64, nodes: Value) {
    receive(tab, revision, nodes, json!([]));
}

fn receive(tab: &mut Tab, revision: u64, nodes: Value, fonts: Value) {
    let json = json!({
        "schemaVersion":4,"projectId":tab.project,"slug":"p","name":tab.name(),
        "revision":revision,"nodes":nodes,
        "tokens":[],"styles":[],"assets":[],"fonts":fonts,
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"}
    })
    .to_string();
    tab.receive(Arc::new(Document::parse(&json).unwrap()), json);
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
