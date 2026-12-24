//! The words of a missing reference, and that finding them stays cheap whatever was asked.
use super::super::Candidate;
use super::*;
use crate::Snapshot;
use serde_json::json;
use std::time::{Duration, Instant};

/// A project with color tokens `t0000`…, and masters `m0`… between plain frames.
fn project(tokens: usize, masters: usize) -> Candidate {
    let tokens: Vec<_> = (0..tokens)
        .map(|i| json!({"id":format!("t{i:04}"),"name":"T","type":"color","value":"#000000"}))
        .collect();
    let mut nodes = vec![json!({"id":"p","parentId":null,"sortKey":0,"kind":"page","props":{}})];
    for i in 0..masters {
        nodes.push(
            json!({"id":format!("m{i}"),"parentId":"p","sortKey":2 * i,"kind":"frame",
            "props":{"width":1,"height":1,"component":{"name":"M"}}}),
        );
        nodes.push(
            json!({"id":format!("f{i}"),"parentId":"p","sortKey":2 * i + 1,"kind":"frame",
            "props":{"width":1,"height":1}}),
        );
    }
    let snapshot: Snapshot = serde_json::from_value(json!({
        "schemaVersion":4,"projectId":"p","slug":"p","name":"p","revision":1,
        "retention":{"oldestCommitRevision":0,"idempotencyPolicy":"bounded"},
        "tokens":tokens,"styles":[],"assets":[],"fonts":[],"notes":[],"nodes":nodes
    }))
    .unwrap();
    Candidate::from_snapshot(&snapshot)
}

fn told(lookup: &dyn Lookup, key: &str) -> (String, Option<String>) {
    let error = missing_reference(lookup, key).expect(key);
    (error.message, error.node.unwrap().suggestion)
}

#[test]
fn the_closest_come_first_and_a_long_list_is_cut() {
    let lookup = project(12, 2);
    let (message, near) = told(&lookup, "token:t001");
    assert_eq!(near.as_deref(), Some("t0001"), "{message}");
    let (message, near) = told(&lookup, "token:accent");
    assert_eq!(near, None);
    assert!(
        message.ends_with("existing tokens: t0000, t0001, t0002, t0003, t0004, t0005, t0006, t0007, t0008, t0009 and 2 more"),
        "{message}"
    );
    let (message, near) = told(&lookup, "component:card");
    assert_eq!(near, None);
    assert!(
        message.ends_with("existing components: m0, m1"),
        "{message}"
    );
    // A list too long to rank is told in ID order; a close ID is still found.
    let lookup = project(RANKED + 1, 0);
    let (message, _) = told(&lookup, "token:xxxx9");
    assert!(message.contains(": t0000, t0001, "), "{message}");
    let (_, near) = told(&lookup, "token:T19999");
    assert_eq!(near.as_deref(), Some("t1999"));
}

/// A reference takes any string: as many characters as a text holds against as many tokens as a
/// project holds were billions of comparisons, twice.
#[test]
fn an_oversized_id_costs_no_comparison() {
    let lookup = project(crate::validate::tokens::MAX_TOKENS, 0);
    let id = "t".repeat(65_536);
    let started = Instant::now();
    let (message, near) = told(&lookup, &format!("token:{id}"));
    let took = started.elapsed();
    assert!(took < Duration::from_secs(5), "{took:?}");
    assert_eq!(near, None);
    assert!(message.len() < 400, "{} B", message.len());

    // Counting its characters once per master alone would be billions of steps.
    let lookup = project(0, 100_000);
    let started = Instant::now();
    let (_, near) = told(&lookup, &format!("component:{id}"));
    let took = started.elapsed();
    assert!(took < Duration::from_secs(5), "{took:?}");
    assert_eq!(near, None);
}
