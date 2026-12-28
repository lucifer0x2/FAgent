//! Tabs on synthetic snapshots, for unit tests.
use super::Tab;
use crate::board::{Document, ResourceKind};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    sync::{Arc, LazyLock},
    time::Instant,
};

/// The font of every fixture.
pub const FONT: &str = "noto";
/// The images of every fixture. Only their manifests exist.
pub const IMAGES: [&str; 2] = ["logo", "photo"];
pub static FONT_BYTES: &[u8] = include_bytes!("../../../../renderer/fonts/NotoSans.ttf");

pub fn node(id: &str, parent: Option<&str>, kind: &str, props: Value) -> Value {
    json!({"id":id,"parentId":parent,"sortKey":0,"kind":kind,"props":props})
}

/// A tab that has received `nodes` and not looked at them yet.
pub fn tab(nodes: Value) -> Tab {
    named("p", "P", nodes)
}

/// [`tab`] of a project of its own.
pub fn named(project: &str, name: &str, nodes: Value) -> Tab {
    let mut tab = Tab::new(project.into(), name.into());
    receive(&mut tab, 1, nodes);
    tab
}

/// A computed tab whose texts use [`FONT`].
pub fn with_text(nodes: Value) -> Tab {
    let mut tab = tab(nodes);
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

/// The tab receives `nodes` as `revision` of its project.
pub fn receive(tab: &mut Tab, revision: u64, nodes: Value) {
    let json = snapshot(&tab.project, tab.name(), revision, nodes);
    tab.receive(Arc::new(Document::parse(&json).unwrap()));
}

/// As manifests name content.
pub fn hash(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What a server sends for a project with `nodes`.
pub fn snapshot(project: &str, name: &str, revision: u64, nodes: Value) -> String {
    static FONT_HASH: LazyLock<String> = LazyLock::new(|| hash(FONT_BYTES));
    let images = IMAGES.map(|id| {
        json!({"id":id,"contentHash":format!("hash of {id}"),"mediaType":"image/png",
            "byteSize":1,"relativeKey":id,"width":3,"height":2,"status":"ready"})
    });
    json!({
        "schemaVersion":4,"projectId":project,"slug":"p","name":name,
        "revision":revision,"nodes":nodes,"tokens":[],"styles":[],"assets":images,
        "fonts":[{"id":FONT,"family":"Noto Sans","weight":400,"style":"normal","assetId":null,
            "bundledId":FONT,"contentHash":*FONT_HASH,"license":"OFL","status":"ready"}],
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"}
    })
    .to_string()
}

/// A document of what `partial` has of a snapshot; what a snapshot must have besides is made up.
pub fn document(partial: Value) -> Document {
    let mut snapshot: Value = serde_json::from_str(&snapshot("p", "P", 1, json!([]))).unwrap();
    snapshot["assets"] = json!([]);
    snapshot["fonts"] = json!([]);
    let given = partial.as_object().unwrap().clone();
    snapshot.as_object_mut().unwrap().extend(given);
    for (list, rest) in [
        ("tokens", json!({"type":"color"})),
        (
            "assets",
            json!({"contentHash":"h","byteSize":1,"relativeKey":"k","width":null,"height":null,
                "status":"ready"}),
        ),
        (
            "fonts",
            json!({"assetId":null,"bundledId":null,"contentHash":null,"license":null,
                "status":"ready"}),
        ),
    ] {
        for item in snapshot[list].as_array_mut().unwrap() {
            for (key, value) in rest.as_object().unwrap() {
                let item = item.as_object_mut().unwrap();
                item.entry(key.clone()).or_insert_with(|| value.clone());
            }
        }
    }
    Document::parse(&snapshot.to_string()).unwrap()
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
