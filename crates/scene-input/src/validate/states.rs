//! Flat, paint-only interaction variants. Geometry always uses resting properties.
use super::{scope::Resolver, stroke::validate_stroke, values::*};
use crate::{error::*, model::NodeKind, props_catalog::PropScope};
use serde_json::Value;

pub const STATES: [&str; 4] = ["hover", "pressed", "focus", "disabled"];

fn keys(kind: &NodeKind) -> Vec<&'static str> {
    if *kind == NodeKind::Vector {
        return vec!["fill", "opacity", "stroke"];
    }
    let mut keys = vec!["fill", "opacity", "radius"];
    if PropScope::Box.allows(kind) {
        keys.extend(["cornerSmoothing", "stroke", "shadow"]);
    }
    keys
}

fn unknown(field: &str, allowed: &[&str]) -> StorageError {
    with_allowed(
        StorageError::validation(field, "Unsupported interaction state or visual property"),
        allowed,
    )
}

/// A state key outside this kind's list; a shadow on a non-box kind says how to get one.
fn unknown_key(prefix: &str, key: &str, kind: &NodeKind, allowed: &[&str]) -> StorageError {
    let field = format!("{prefix}.{key}");
    if key != "shadow" {
        return unknown(&field, allowed);
    }
    let message = super::shadow::needs_box("Shadow in an interaction state", kind);
    with_allowed(StorageError::validation(&field, &message), allowed)
}

fn with_allowed(mut e: StorageError, allowed: &[&str]) -> StorageError {
    e.node_context().allowed_keys = Some(allowed.iter().map(|k| (*k).into()).collect());
    e
}

fn at(mut e: StorageError, prefix: &str, key: &str) -> StorageError {
    let suffix = e.field.as_deref().unwrap_or(key);
    e.field = Some(
        if suffix.starts_with("stroke.")
            || suffix.starts_with("stroke[")
            || suffix.starts_with("fill.")
            || suffix.starts_with("shadow[")
        {
            format!("{prefix}.{suffix}")
        } else {
            format!("{prefix}.{key}")
        },
    );
    e
}

impl Resolver<'_> {
    /// Shape-check before traversing refs so unknown nested keys never hide behind ref errors.
    pub(super) fn check_states(&self, kind: &NodeKind, states: &Value) -> Result<()> {
        let states = states
            .as_object()
            .ok_or_else(|| StorageError::validation("props.states", "States must be an object"))?;
        let allowed = keys(kind);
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
                    return Err(unknown_key(&prefix, key, kind, &allowed));
                }
                // Refs are checked by resolve_states; literals (gradients included) share the
                // base prop checks.
                if value.is_object()
                    && !matches!(key.as_str(), "stroke" | "shadow")
                    && value.get("type").is_none()
                {
                    continue;
                }
                let vector = *kind == NodeKind::Vector;
                let result = match key.as_str() {
                    "fill" if vector => super::vector::fill(value),
                    "fill" => super::paint::paint(value, kind),
                    "opacity" | "cornerSmoothing" => number(value, 0., 1., key),
                    "radius" => super::quad::radius(value),
                    "stroke" if vector => super::vector::stroke(value, "stroke"),
                    "stroke" => validate_stroke(value),
                    "shadow" => super::shadow::shadow(value),
                    _ => unreachable!(),
                };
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
        let allowed = keys(kind);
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
                    return Err(unknown_key(&prefix, key, kind, &allowed));
                }
                let vector = *kind == NodeKind::Vector;
                let result = match key.as_str() {
                    "fill" if vector && super::vector::is_none(v) => Ok(()),
                    "stroke" if vector => self.resolve_vector_stroke(v, "stroke"),
                    "stroke" => self.resolve_stroke(v),
                    "shadow" => self.resolve_shadow(v),
                    "fill" => self.resolve_paint(v).map(|resolved| *v = resolved),
                    "radius" => self.resolve_quad(v, "dimension", "radius"),
                    key => self
                        .resolve_value(
                            v,
                            match key {
                                "fill" => "color",
                                "radius" => "dimension",
                                _ => "number",
                            },
                        )
                        .map(|resolved| *v = resolved),
                };
                result.map_err(|e| at(e, &prefix, key))?;
            }
        }
        self.check_states(kind, value)
    }
}
