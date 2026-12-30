//! Flat, paint-only interaction variants. Geometry always uses resting properties.
use super::{
    look::{look, state_keys},
    scope::Resolver,
};
use crate::{error::*, model::NodeKind};
use serde_json::Value;

pub const STATES: [&str; 4] = ["hover", "pressed", "focus", "disabled"];

fn unknown(field: &str, allowed: &[&str]) -> StorageError {
    with_allowed(
        StorageError::validation(field, "Unsupported interaction state or visual property"),
        allowed,
    )
}

fn with_allowed(mut e: StorageError, allowed: &[&str]) -> StorageError {
    e.node_context().allowed_keys = Some(allowed.iter().map(|k| (*k).into()).collect());
    e
}

fn at(mut e: StorageError, prefix: &str, key: &str) -> StorageError {
    // An error that names a place in the value keeps it: `stroke.width`, `shadow[1].blur`.
    let place = e.field.as_deref().and_then(|field| field.strip_prefix(key));
    let place = place.filter(|place| place.starts_with(['.', '[']));
    e.field = Some(format!("{prefix}.{key}{}", place.unwrap_or_default()));
    e
}

/// Whether a state's `fill` is an object that names no paint, as states once took it.
fn is_no_paint(fill: &Value) -> bool {
    let is_named = |key: &str| fill.get(key).is_some();
    fill.is_object() && !["type", "tokenId", "styleId"].into_iter().any(is_named)
}

/// Refuses such a `fill` in the states of a node that is written and in those of its overrides.
pub(super) fn check_written(props: &Value) -> Result<()> {
    let overrides = props.get("overrides").and_then(Value::as_object);
    let overrides = overrides.into_iter().flatten();
    let patches = overrides.map(|(target, patch)| (format!("props.overrides.{target}"), patch));
    for (at, props) in std::iter::once(("props".to_owned(), props)).chain(patches) {
        let states = props.get("states").and_then(Value::as_object);
        for (name, state) in states.into_iter().flatten() {
            if let Some(fill) = state.get("fill").filter(|fill| is_no_paint(fill)) {
                let field = format!("{at}.states.{name}.fill");
                super::paint::check_paint(fill, &field)?;
            }
        }
    }
    Ok(())
}

impl Resolver<'_> {
    /// Shape-check before traversing refs so unknown nested keys never hide behind ref errors.
    pub(super) fn check_states(&self, kind: &NodeKind, states: &Value) -> Result<()> {
        let states = states
            .as_object()
            .ok_or_else(|| StorageError::validation("props.states", "States must be an object"))?;
        let allowed = state_keys(kind);
        for (name, state) in states {
            let prefix = format!("props.states.{name}");
            if !STATES.contains(&name.as_str()) {
                return Err(unknown(&prefix, &STATES));
            }
            let state = state.as_object().ok_or_else(|| {
                StorageError::validation(&prefix, "State must be a flat visual property object")
            })?;
            for (key, value) in state {
                if !allowed.contains(&key.as_str()) {
                    return Err(unknown(&format!("{prefix}.{key}"), &allowed));
                }
                // What a project has from before this was checked keeps showing the resting fill.
                if key == "fill" && is_no_paint(value) {
                    continue;
                }
                let result = look(key).map_or(Ok(()), |look| (look.check)(value, kind));
                result.map_err(|e| at(e, &prefix, key))?;
            }
        }
        Ok(())
    }

    pub(super) fn resolve_states(&self, kind: &NodeKind, value: &mut Value) -> Result<()> {
        // Check only shape/keys here: stroke refs must resolve before literal validation.
        let Some(states) = value.as_object_mut() else {
            return self.check_states(kind, value);
        };
        let allowed = state_keys(kind);
        for (name, state) in states {
            let prefix = format!("props.states.{name}");
            if !STATES.contains(&name.as_str()) {
                return Err(unknown(&prefix, &STATES));
            }
            let state = state.as_object_mut().ok_or_else(|| {
                StorageError::validation(&prefix, "State must be a flat visual property object")
            })?;
            for (key, v) in state {
                if !allowed.contains(&key.as_str()) {
                    return Err(unknown(&format!("{prefix}.{key}"), &allowed));
                }
                let result = look(key).map_or(Ok(()), |look| (look.resolve)(self, v, kind));
                result.map_err(|e| at(e, &prefix, key))?;
            }
        }
        self.check_states(kind, value)
    }
}
