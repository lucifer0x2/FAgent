//! Key-level checks of authored properties against the shared property catalog.
use crate::{
    error::*,
    instances::INSTANCE_KEYS,
    model::*,
    props_catalog::{allowed_props, prop_spec, required_props, PropScope},
    props_suggest::suggest_prop,
};
use serde_json::{Map, Value};

/// Every resolved key must exist in the catalog and be allowed on this node kind.
pub(super) fn check_keys(kind: &NodeKind, props: &Map<String, Value>) -> Result<()> {
    for key in props.keys() {
        if *kind == NodeKind::Instance && !allowed_props(kind).contains(&key.as_str()) {
            let mut e = key_error(kind, key, "Instances accept only their explicit instance properties; override a descendant through overrides");
            let allowed = allowed_props(kind);
            e.node_context().suggestion =
                crate::suggest_among(key, allowed.iter().copied()).map(Into::into);
            return Err(e);
        }
        if *kind == NodeKind::Instance {
            // `INSTANCE_KEYS` is the instance's list; the expanded root (of its master's
            // kind) is checked against the catalog scopes, `layout` included.
            continue;
        }
        match prop_spec(key) {
            None => {
                let suggestion = suggest_prop(key);
                let hint = suggestion
                    .map(|s| format!("; did you mean '{s}'?"))
                    .unwrap_or_default();
                let message = format!(
                    "Unsupported authored property '{key}' on {} node{hint}",
                    kind.as_str()
                );
                let mut e = key_error(kind, key, &message);
                e.node_context().suggestion = suggestion.map(Into::into);
                return Err(e);
            }
            Some(spec) if !spec.scope.allows(kind) => {
                if key == "shadow" && *kind == NodeKind::Vector {
                    let message = super::shadow::needs_box("Shadow");
                    return Err(key_error(kind, key, &message));
                }
                let message = format!(
                    "{} ('{key}' on {} node)",
                    spec.scope.requirement(),
                    kind.as_str()
                );
                return Err(key_error(kind, key, &message));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

/// The props of an instance patch the root of its master, so it takes only what that kind has: an
/// instance of a vector has no layout, theme, clip, corners or shadow.
pub(super) fn check_instance_of(master: &Node, instance: &Node) -> Result<()> {
    let applies = |key: &str| {
        prop_spec(key)
            .is_none_or(|spec| spec.scope == PropScope::Instance || spec.scope.allows(&master.kind))
    };
    let mut keys = instance.props.as_object().into_iter().flat_map(Map::keys);
    let Some(key) = keys.find(|key| !applies(key)) else {
        return Ok(());
    };
    let message = format!(
        "'{key}' does not apply to an instance of `{}`, which is a {}; put the instance in a frame for that",
        master.id,
        master.kind.as_str()
    );
    let mut e = StorageError::validation(&format!("props.{key}"), &message);
    let allowed = INSTANCE_KEYS.iter().filter(|key| applies(key));
    e.node_context().allowed_keys = Some(allowed.map(|key| (*key).into()).collect());
    Err(e)
}

/// Required keys (text content and metrics, image asset) must be present.
pub(super) fn check_required(kind: &NodeKind, props: &Map<String, Value>) -> Result<()> {
    if *kind == NodeKind::Text && !props.contains_key("fontId") {
        return Err(StorageError::validation(
            "fontId",
            "Text requires fontId or fontFamily, directly or through a text style",
        ));
    }
    for key in required_props(kind) {
        if !props.contains_key(key) {
            let message = match prop_spec(key).map(|spec| spec.scope) {
                Some(PropScope::Image) => "Image requires an existing asset",
                Some(PropScope::Instance) => "Instance requires a componentId",
                Some(PropScope::Vector) => {
                    return Err(StorageError::validation(
                        "props.path",
                        super::vector::PATH_REQUIRED,
                    ))
                }
                _ => {
                    "Text requires explicit text, fontId, fontSize and lineHeight (or a text style)"
                }
            };
            return Err(StorageError::validation(key, message));
        }
    }
    Ok(())
}

fn key_error(kind: &NodeKind, key: &str, message: &str) -> StorageError {
    let mut e = StorageError::validation(&format!("props.{key}"), message);
    let node = e.node_context();
    node.node_kind = Some(kind.as_str().into());
    node.allowed_keys = Some(allowed_props(kind).into_iter().map(Into::into).collect());
    e
}
