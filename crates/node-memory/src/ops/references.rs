//! The references an operation writes, for `others`: only those that have to exist whatever
//! else about the operation is corrected. One in a property its node does not take goes away
//! with that property.
use crate::store::Store;
use fagent_scene_input::instances::OVERRIDE_KEYS;
use fagent_scene_input::validate::{alias_targets, reference_keys};
use fagent_scene_input::{allowed_props, prop_spec, NodeKind, Operation};
use serde_json::Value;
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};

/// A reference and where it stands below `overrides`: a hash of the keys on the way, since a
/// path may be as long as the request and stand above as many references.
pub(super) type Placed = (u64, String);

/// The `reference_keys` the operation itself is checked for, on `store` as it finds it.
pub(super) fn direct(store: &Store, op: &Operation) -> BTreeSet<String> {
    let (kind, props) = match op {
        Operation::CreateNode { kind, props, .. } => (Some(kind), props),
        Operation::UpdateNode { id, props, .. } => {
            (store.get(id).map(|slot| &slot.node.kind), props)
        }
        Operation::UpsertToken { token } => {
            let targets = alias_targets(token).into_iter();
            return targets.map(|id| format!("token:{id}")).collect();
        }
        Operation::UpsertStyle { style } => {
            let mut keys = reference_keys(&style.value);
            // A fill style is a paint or a list of them, a text style may have one.
            let mut listed = style.value.as_array().into_iter().flatten();
            let one = is_image(&style.value) || is_image(&style.value["fill"]);
            let image = one || listed.any(is_image);
            keys.retain(|key| match key.split_once(':') {
                Some(("token" | "font", _)) => true,
                Some(("asset", _)) => image,
                _ => false,
            });
            return keys;
        }
        _ => return BTreeSet::new(),
    };
    let allowed = kind.map(allowed_props);
    let taken = |key: &str| match &allowed {
        Some(allowed) => allowed.contains(&key),
        None => prop_spec(key).is_some(),
    };
    let mut found = Vec::new();
    for (key, value) in props.as_object().into_iter().flatten() {
        if key != "overrides" && taken(key) {
            property(0, key, value, &mut found);
        }
    }
    found.into_iter().map(|(_, key)| key).collect()
}

/// The ID of the instance on whose `overrides` operation `op` writes, and what it writes.
pub(super) fn overrides<'a>(store: &Store, op: &'a Operation) -> Option<(&'a str, &'a Value)> {
    let (id, kind, props) = match op {
        Operation::CreateNode {
            id, kind, props, ..
        } => (id, kind, props),
        Operation::UpdateNode { id, props, .. } => (id, &store.get(id)?.node.kind, props),
        _ => return None,
    };
    let overrides = props.get("overrides")?;
    (*kind == NodeKind::Instance).then_some((id, overrides))
}

/// The references in `overrides`: they are checked on what the instance holds when the batch
/// ends, not by the operation that writes them.
pub(super) fn overridden(overrides: &Value) -> Vec<Placed> {
    let mut found = Vec::new();
    for (target, patch) in overrides.as_object().into_iter().flatten() {
        let target = place(0, target);
        for (key, value) in patch.as_object().into_iter().flatten() {
            if OVERRIDE_KEYS.contains(&key.as_str()) {
                property(target, key, value, &mut found);
            }
        }
    }
    found
}

fn place(above: u64, step: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    (above, step).hash(&mut hasher);
    hasher.finish()
}

/// The references of property `key`: itself one, or tokens, styles and images in its value.
fn property(above: u64, key: &str, value: &Value, found: &mut Vec<Placed>) {
    let at = place(above, key);
    let kind = match key {
        "styleId" => "style",
        "fontId" => "font",
        "assetId" => "asset",
        "componentId" => "component",
        _ => return nested(at, value, found),
    };
    if let Some(id) = value.as_str() {
        found.push((at, format!("{kind}:{id}")));
    }
}

/// Whether it is a paint that takes an asset.
fn is_image(paint: &Value) -> bool {
    paint["type"] == "image"
}

fn nested(at: u64, value: &Value, found: &mut Vec<Placed>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                match (key.as_str(), inner.as_str()) {
                    ("tokenId", Some(id)) => found.push((at, format!("token:{id}"))),
                    ("styleId", Some(id)) => found.push((at, format!("style:{id}"))),
                    ("assetId", Some(id)) if is_image(value) => {
                        found.push((at, format!("asset:{id}")));
                    }
                    _ => nested(place(at, key), inner, found),
                }
            }
        }
        Value::Array(items) => {
            for (index, value) in items.iter().enumerate() {
                nested(place(at, &index.to_string()), value, found);
            }
        }
        _ => {}
    }
}
