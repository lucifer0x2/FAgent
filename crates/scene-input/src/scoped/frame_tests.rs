//! `resolve_frame`: equal to the full resolution of valid snapshots, one resource build per
//! shared revision, and full validation's structural errors for corrupt rows.
use crate::read_scope::{resource_builds, ReadView, ScopeIndex, ScopedSnapshot, SharedResources};
use crate::{frame_input, ResolvedNodes, SceneOptions, Snapshot};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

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

const TOO_MANY: &str = "Frame exceeds 2048 render nodes";
const AROUND_TOO_LARGE: &str = "Frame is inside an instance of more than 20000 nodes";
const TOO_DEEP: &str = "Tree exceeds maximum depth 128";

fn node(id: &str, parent: &str, kind: &str, props: Value) -> Value {
    json!({"id":id,"parentId":parent,"sortKey":0,"kind":kind,"props":props})
}

fn boxed(id: &str, parent: &str) -> Value {
    node(id, parent, "frame", json!({"width":10,"height":10}))
}

/// What a frame resolves to, through the index of a snapshot and through a view of it: the
/// number of nodes it draws, or the error.
fn drawn(s: &Snapshot, frame: &str) -> Result<usize, String> {
    let view = ReadView::new(s.clone());
    let one = |read: ScopedSnapshot<'_>| {
        let input = read
            .resolve_frame(frame, "default")
            .and_then(|resolved| frame_input(s, &resolved, &options(frame)));
        let nodes = |input: Value| input["nodes"].as_array().unwrap().len();
        input.map(nodes).map_err(|error| error.message)
    };
    let indexed = one(scoped(s));
    assert_eq!(one(view.scoped()), indexed, "{frame}");
    indexed
}

#[test]
fn a_frame_has_2048_nodes_at_most_and_hidden_ones_count() {
    // The frame is in a group on the page: what is around it is not drawn.
    let rows = |count: usize| {
        let hidden = |i| {
            let props = json!({"width":1,"height":1,"visible":false});
            node(&format!("h{i}"), "full", "rectangle", props)
        };
        let mut nodes = vec![boxed("around", "p"), boxed("full", "around")];
        nodes.extend((0..count - 1).map(hidden));
        snapshot(json!(nodes))
    };
    let most = rows(2048);
    assert_eq!(drawn(&most, "full"), Ok(2048));
    let more = rows(2049);
    assert_eq!(drawn(&more, "full"), Err(TOO_MANY.into()));
    // As the full path says it, which resolves the frame first.
    let full = ResolvedNodes::new(&more, "default").unwrap();
    let error = frame_input(&more, &full, &options("full")).unwrap_err();
    assert_eq!(
        (&*error.code, &*error.message),
        ("INVALID_REQUEST", TOO_MANY)
    );
    assert_eq!(drawn(&more, "f"), Ok(2), "the others are drawn");
}

#[test]
fn nodes_of_instances_count_and_a_part_of_a_large_one_is_drawn() {
    let part = |i| {
        let props = json!({"width":1,"height":1});
        node(&format!("d{i}"), "big", "rectangle", props)
    };
    let project = |parts: usize| {
        let component = json!({"width":10,"height":10,"component":{"name":"Big"}});
        let mut nodes = vec![
            node("big", "p", "frame", component),
            boxed("inner", "big"),
            node("leaf", "inner", "rectangle", json!({"width":1,"height":1})),
            boxed("host", "p"),
            node("use", "host", "instance", json!({"componentId":"big"})),
        ];
        nodes.extend((0..parts).map(part));
        snapshot(json!(nodes))
    };
    // The host, the instance, `inner` and `leaf`.
    assert_eq!(drawn(&project(2044), "host"), Ok(2048));
    let large = project(3000);
    assert_eq!(drawn(&large, "host"), Err(TOO_MANY.into()));
    assert_eq!(drawn(&large, "use/inner"), Ok(2));
    // Its two nodes are not what is too much.
    let huge = project(20_000);
    assert_eq!(drawn(&huge, "use/inner"), Err(AROUND_TOO_LARGE.into()));
    assert_eq!(drawn(&huge, "host"), Err(TOO_MANY.into()));
    // The same for a frame in a slot of an instance, whose own nodes are counted first.
    let slot = json!({"width":10,"height":10,"slot":true});
    let component = json!({"width":10,"height":10,"component":{"name":"C"}});
    let inside = json!({"width":10,"height":10,"slotId":"slot"});
    let slotted = |count: usize| {
        let part = |i| {
            let props = json!({"width":1,"height":1});
            node(&format!("s{i}"), "inside", "rectangle", props)
        };
        let mut nodes = vec![
            node("c", "p", "frame", component.clone()),
            node("slot", "c", "frame", slot.clone()),
            boxed("host", "p"),
            node("use", "host", "instance", json!({"componentId":"c"})),
            node("inside", "use", "frame", inside.clone()),
        ];
        nodes.extend((0..count).map(part));
        snapshot(json!(nodes))
    };
    assert_eq!(drawn(&slotted(2), "inside"), Ok(3));
    let huge = slotted(20_000);
    assert_eq!(drawn(&huge, "inside"), Err(AROUND_TOO_LARGE.into()));
}

/// A project that takes seconds and gigabytes where all of a frame is made first.
#[test]
fn a_frame_far_past_the_limits_is_refused_at_once_and_alone() {
    let mut nodes = vec![boxed("deep", "p")];
    let mut above = "deep".to_owned();
    for level in 0..20_000 {
        let id = format!("l{level}");
        nodes.push(boxed(&id, &above));
        above = id;
    }
    // Each component holds eight of the next: more than two million nodes.
    for level in 0..8 {
        let component = json!({"width":10,"height":10,"component":{"name":"C"}});
        let id = format!("c{level}");
        nodes.push(node(&id, "p", "frame", component));
        let next = format!("c{}", level + 1);
        for i in 0..8 {
            nodes.push(match level {
                7 => boxed(&format!("{id}-{i}"), &id),
                _ => {
                    let props = json!({"componentId":next});
                    node(&format!("{id}-{i}"), &id, "instance", props)
                }
            });
        }
    }
    nodes.push(boxed("wide", "p"));
    nodes.push(node("w", "wide", "instance", json!({"componentId":"c1"})));
    let s = snapshot(json!(nodes));
    let view = ReadView::new(s.clone());
    for (read, by) in [(scoped(&s), "index"), (view.scoped(), "view")] {
        assert!(read.resolve_frame("f", "default").is_ok());
        for (frame, message) in [("deep", TOO_DEEP), ("wide", TOO_MANY)] {
            let quickest = (0..5).map(|_| {
                let start = Instant::now();
                let error = read.resolve_frame(frame, "default").err().unwrap();
                assert_eq!(error.message, message);
                start.elapsed()
            });
            let quickest = quickest.min().unwrap();
            println!("{frame} by {by}: {quickest:?}");
            assert!(
                quickest < Duration::from_millis(50),
                "{frame}: {quickest:?}"
            );
        }
    }
}

#[test]
fn a_frame_may_be_as_deep_as_a_batch_can_make_it() {
    // The page and the frame are two of the 128.
    let chain = |below: usize| {
        let id = |level| match level {
            0 => "deep".to_owned(),
            _ => format!("l{level}"),
        };
        let below = (1..=below).map(|level| boxed(&id(level), &id(level - 1)));
        let nodes: Vec<_> = [boxed("deep", "p")].into_iter().chain(below).collect();
        snapshot(json!(nodes))
    };
    let valid = |s: &Snapshot| crate::validate::Candidate::from_snapshot(s).validate();
    let deepest = chain(126);
    valid(&deepest).unwrap();
    assert_eq!(drawn(&deepest, "deep"), Ok(127));
    let deeper = chain(127);
    assert_eq!(valid(&deeper).unwrap_err().message, TOO_DEEP);
    assert_eq!(drawn(&deeper, "deep"), Err(TOO_DEEP.into()));
}
