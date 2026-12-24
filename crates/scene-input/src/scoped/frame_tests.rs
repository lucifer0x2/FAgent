//! `resolve_frame`: equal to the full resolution of valid snapshots, one resource build per
//! shared revision, and full validation's structural errors for corrupt rows.
use crate::read_scope::{resource_builds, ScopeIndex, ScopedSnapshot, SharedResources};
use crate::{frame_input, ResolvedNodes, SceneOptions, Snapshot};
use serde_json::{json, Value};
use std::sync::Arc;

fn snapshot(extra: Value) -> Snapshot {
    let mut nodes = vec![
        json!({"id":"p","parentId":null,"sortKey":0,"kind":"page","props":{}}),
        json!({"id":"m","parentId":"p","sortKey":0,"kind":"frame",
            "props":{"width":40,"height":20,"fill":{"tokenId":"c"},"component":{"name":"M"}}}),
        json!({"id":"f","parentId":"p","sortKey":1,"kind":"frame","props":{"width":200,"height":100}}),
        json!({"id":"i","parentId":"f","sortKey":0,"kind":"instance","props":{"componentId":"m"}}),
        json!({"id":"g","parentId":"p","sortKey":2,"kind":"frame","props":{"width":50,"height":50}}),
    ];
    nodes.extend(extra.as_array().cloned().unwrap_or_default());
    serde_json::from_value(json!({
        "schemaVersion":4,"projectId":"p","slug":"p","name":"p","revision":1,"nodes":nodes,
        "tokens":[{"id":"c","name":"c","type":"color","value":{"default":"#112233","themes":{}}}],
        "styles":[],"assets":[],"fonts":[],"notes":[],
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"}
    }))
    .unwrap()
}

fn scoped(snapshot: &Snapshot) -> ScopedSnapshot<'_> {
    ScopedSnapshot::from_validated(snapshot, Arc::new(ScopeIndex::new(snapshot)))
}

fn options(frame: &str) -> SceneOptions {
    SceneOptions {
        frame_id: frame.into(),
        width: 200.,
        height: 100.,
        theme: "default".into(),
        state: "default".into(),
    }
}

#[test]
fn frame_input_equals_the_full_resolution() {
    let s = snapshot(json!([]));
    let full = ResolvedNodes::new(&s, "default").unwrap();
    for frame in ["f", "g", "m", "i/m"] {
        let scoped = scoped(&s).resolve_frame(frame, "default");
        let expected = frame_input(&s, &full, &options(frame));
        let actual = scoped.and_then(|r| frame_input(&s, &r, &options(frame)));
        assert_eq!(
            actual.map_err(|e| e.message),
            expected.map_err(|e| e.message)
        );
    }
    let missing = scoped(&s).resolve_frame("absent", "default").err().unwrap();
    assert_eq!(missing.message, "frameId must identify a frame");
}

#[test]
fn shared_resources_build_once_per_revision() {
    let s = snapshot(json!([]));
    let (index, resources) = (Arc::new(ScopeIndex::new(&s)), SharedResources::default());
    let before = resource_builds();
    for frame in ["f", "g", "m"] {
        let read = ScopedSnapshot::from_validated(&s, Arc::clone(&index));
        read.with_resources(&resources)
            .resolve_frame(frame, "default")
            .unwrap();
    }
    assert_eq!(resource_builds() - before, 1);
}

#[test]
fn corrupt_ancestry_fails_only_that_frame_with_validation_errors() {
    let corrupt = json!([
        {"id":"orphan","parentId":"gone","sortKey":0,"kind":"frame","props":{"width":10,"height":10}},
        {"id":"a","parentId":"b","sortKey":0,"kind":"frame","props":{"width":10,"height":10}},
        {"id":"b","parentId":"a","sortKey":0,"kind":"frame","props":{"width":10,"height":10}},
        {"id":"leaf","parentId":"t","sortKey":0,"kind":"frame","props":{"width":10,"height":10}},
        {"id":"t","parentId":"p","sortKey":3,"kind":"text","props":{"text":"x"}}
    ]);
    let s = snapshot(corrupt);
    let read = scoped(&s);
    let error = |frame: &str| read.resolve_frame(frame, "default").err().unwrap();
    assert!(error("orphan")
        .message
        .contains("Parent `gone` of `orphan` does not exist"));
    assert!(error("a").message.starts_with("Tree cycle detected"));
    assert!(error("leaf").message.contains("is a text; parent must be"));
    assert_eq!(error("orphan").code, "VALIDATION_FAILED");
    assert!(
        read.resolve_frame("f", "default").is_ok(),
        "valid frames still resolve"
    );
}
