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
    let error = missing_reference(lookup, key, &[]).expect(key);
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

fn rejected(project: &Candidate, op: serde_json::Value) -> StorageError {
    let op = serde_json::from_value(op).expect("an operation");
    let applied = project.clone().apply(&op, &mut Default::default());
    applied.expect_err("rejected")
}

/// A caller that takes the suggestion must not run into the next error: a token that is an alias
/// of itself, an instance inside its own component.
#[test]
fn what_is_being_written_is_not_offered() {
    let empty = project(0, 0);
    let token = |id: &str, target: &str| {
        json!({"op": "upsert_token", "token": {"id": id, "name": id, "type": "color",
            "value": {"aliasId": target}}})
    };
    for (id, target) in [("brand-600", "brand-500"), ("accent", "ink")] {
        let error = rejected(&empty, token(id, target));
        assert!(
            error
                .message
                .ends_with("; the project has no other color tokens"),
            "{error}"
        );
        assert_eq!(error.node.unwrap().suggestion, None);
    }
    let error = rejected(&project(2, 0), token("t0002", "t0009"));
    assert_eq!(error.node.unwrap().suggestion.as_deref(), Some("t0000"));

    let instance = |parent: &str| {
        json!({"op": "create_node", "id": "i", "kind": "instance", "parentId": parent,
            "props": {"componentId": "cards"}})
    };
    let mut masters = project(0, 0);
    for (id, parent, kind, props) in [
        ("f", "p", "frame", json!({"width": 1, "height": 1})),
        (
            "card",
            "f",
            "frame",
            json!({"width": 1, "height": 1, "component": {"name": "C"}}),
        ),
        ("g", "card", "group", json!({})),
    ] {
        let op = json!({"op": "create_node", "id": id, "kind": kind, "parentId": parent,
            "props": props});
        let op = serde_json::from_value(op).unwrap();
        masters.apply(&op, &mut Default::default()).unwrap();
    }
    let error = rejected(&masters, instance("g"));
    assert!(
        error
            .message
            .ends_with("; the project has no other components"),
        "{error}"
    );
    assert_eq!(error.node.unwrap().suggestion, None);
    let error = rejected(&masters, instance("f"));
    assert_eq!(error.node.unwrap().suggestion.as_deref(), Some("card"));
}

/// The mistake is the type: there is nothing to import.
#[test]
fn an_id_that_is_no_string_is_not_missing() {
    let font = |font: serde_json::Value| {
        json!({"op": "create_node", "id": "t", "kind": "text", "parentId": "f0",
            "props": {"text": "T", "fontId": font, "fontSize": 12, "lineHeight": 16}})
    };
    let image = json!({"op": "create_node", "id": "i", "kind": "image", "parentId": "f0",
        "props": {"width": 1, "height": 1, "assetId": {"id": "logo"}}});
    let style = json!({"op": "upsert_style", "style": {"id": "s", "name": "S", "kind": "text",
        "value": {"fontId": 7}}});
    for (op, field, message) in [
        (font(json!(7)), "fontId", "fontId takes a font ID"),
        (
            font(json!({"tokenId": "font"})),
            "fontId",
            "fontId takes a font ID",
        ),
        (style, "fontId", "fontId takes a font ID"),
        (image, "assetId", "assetId takes an asset ID"),
    ] {
        let error = rejected(&project(0, 1), op);
        assert_eq!(
            (error.field.as_deref(), &*error.message),
            (Some(field), message)
        );
        assert!(error.node.is_none_or(|node| node.missing.is_none()));
    }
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
