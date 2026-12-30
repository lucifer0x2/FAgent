use super::*;
use fagent_storage::{
    allowed_props,
    instances::{INSTANCE_KEYS, OVERRIDE_KEYS},
    NodeKind, NODE_KINDS,
};

fn text(uri: &str) -> &'static str {
    resources().find(|(known, _, _)| *known == uri).unwrap().2
}

/// The resources whose text has `needle`.
fn holders(needle: &str) -> Vec<&'static str> {
    resources()
        .filter(|(_, _, text)| text.contains(needle))
        .map(|(uri, _, _)| uri)
        .collect()
}

/// The keys whose row lists `kind`, over every property resource.
fn keys_of(kind: &NodeKind) -> Vec<&'static str> {
    let mut keys = Vec::new();
    for (_, _, text) in resources() {
        for row in text.lines().filter(|line| line.starts_with("| `")) {
            let cells: Vec<&str> = row.split('|').map(str::trim).collect();
            let listed = match cells[2].strip_prefix("all but ") {
                Some(other) => other != kind.as_str(),
                None => cells[2] == "all" || cells[2].split(", ").any(|k| k == kind.as_str()),
            };
            if listed {
                keys.push(cells[1].trim_matches('`'));
            }
        }
    }
    keys.sort_unstable();
    keys
}

/// The kinds of effect a commit accepts, and the code for each consumer that leaves one out.
#[test]
fn effects_are_explained_in_their_own_document() {
    let doc = text("skill://fagent/effects.md");
    for spec in fagent_storage::EFFECTS {
        assert!(doc.contains(&format!("| `{}` | {} |", spec.kind, spec.value)));
    }
    let undrawn = include_str!("../jobs/undrawn.rs");
    assert!(undrawn.contains("SVG_EFFECT_NOT_EXPORTED"));
    let limit = format!("At most {} backdrops", fagent_layout::MAX_BACKDROPS);
    for named in [
        "SVG_EFFECT_NOT_EXPORTED",
        "CANVAS_NOT_DRAWN",
        "EFFECT_LIMIT",
        "EFFECT_HIDDEN",
        &limit,
    ] {
        assert!(doc.contains(named), "{named}");
    }
}

#[test]
fn every_kind_and_key_is_published_once() {
    // An instance has its own list, below.
    for kind in NODE_KINDS.iter().filter(|k| **k != NodeKind::Instance) {
        let mut allowed = allowed_props(kind);
        allowed.sort_unstable();
        assert_eq!(keys_of(kind), allowed, "{}", kind.as_str());
    }
    for spec in PROPS {
        let row = format!("| `{}` | {} |", spec.key, spec.scope.label());
        let found = holders(&row);
        assert_eq!(found.len(), 1, "{} is in {found:?}", spec.key);
        // props.md names every key it does not describe, with its resource.
        if found[0] != URI {
            assert!(
                text(URI).contains(&format!("`{}`", spec.key)),
                "{}",
                spec.key
            );
            assert!(text(URI).contains(found[0]), "{}", found[0]);
        }
    }
}

#[test]
fn instance_and_override_key_lists_match_the_validator() {
    let doc = text(instances::URI);
    assert_eq!(allowed_props(&NodeKind::Instance), INSTANCE_KEYS);
    let line = format!("An `instance` accepts only {}.", code_list(INSTANCE_KEYS));
    assert!(doc.contains(&line), "{line}");
    let line = format!(
        "partial props object accepting {}",
        code_list(OVERRIDE_KEYS)
    );
    assert!(doc.contains(&line), "{line}");
}

#[test]
fn every_animation_and_keyframe_key_is_published_once() {
    use fagent_storage::{ANIMATION_KEYS, KEYFRAME_KEYS};
    let doc = text(animations::URI);
    for spec in ANIMATION_KEYS.iter().chain(KEYFRAME_KEYS) {
        let row = format!("| `{}` | {} |", spec.key, spec.value.replace('|', "\\|"));
        assert_eq!(holders(&row), [animations::URI], "{row}");
        assert_eq!(doc.matches(&row).count(), 1, "{row}");
    }
}
