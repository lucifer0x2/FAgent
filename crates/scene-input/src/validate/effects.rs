//! The list `effects`: at most one of each kind, each with the keys of its row in the catalog.
use super::{scope::Resolver, values::*};
use crate::{
    effect_catalog::{effect_spec, EFFECTS},
    error::*,
    model::NodeKind,
};
use fagent_layout::MAX_BLUR;
use serde_json::Value;

/// The keys that take a dimension token.
const LENGTHS: &[&str] = &["radius"];

impl Resolver<'_> {
    pub(super) fn resolve_effects(&self, value: &mut Value) -> Result<()> {
        for (i, effect) in value.as_array_mut().into_iter().flatten().enumerate() {
            for key in LENGTHS {
                let length = effect.get_mut(key).filter(|v| v.is_object());
                if let Some(v) = length {
                    *v = self.resolve_value(v, "dimension").map_err(|mut e| {
                        e.field = Some(format!("effects[{i}].{key}"));
                        e
                    })?;
                }
            }
        }
        Ok(())
    }
}

pub(super) fn effects(v: &Value, kind: &NodeKind) -> Result<()> {
    let list = v.as_array().ok_or_else(|| {
        let message = format!("Effects are a list of objects with a type: {}", kinds());
        StorageError::validation("effects", &message)
    })?;
    for (i, effect) in list.iter().enumerate() {
        let bad = |key: &str, message: &str| {
            StorageError::validation(&format!("effects[{i}]{key}"), message)
        };
        let effect = effect
            .as_object()
            .ok_or_else(|| bad("", "An effect is an object with a type"))?;
        let name = effect.get("type").and_then(Value::as_str).unwrap_or("");
        let spec = effect_spec(name)
            .ok_or_else(|| bad(".type", &format!("Effect type must be {}", kinds())))?;
        if spec.boxes && matches!(kind, NodeKind::Text | NodeKind::Vector) {
            let message = format!("This effect needs a box to show what is behind it; put the {} in a frame and give that the effect", kind.as_str());
            return Err(bad(".type", &message));
        }
        if let Some(key) = effect.keys().find(|k| !spec.keys.contains(&k.as_str())) {
            let message = format!("Unsupported key; {name} takes {}", spec.keys.join(", "));
            return Err(bad(&format!(".{key}"), &message));
        }
        if list[..i].iter().any(|other| other["type"] == name) {
            return Err(bad(".type", "A node has at most one effect of each type"));
        }
        let radius = effect.get("radius").unwrap_or(&Value::Null);
        number(radius, 0., MAX_BLUR.into(), "").map_err(|_| {
            let message = format!(
                "Blur radius is a number 0..{MAX_BLUR} (px, like CSS blur()) or a dimension token"
            );
            bad(".radius", &message)
        })?;
    }
    Ok(())
}

fn kinds() -> String {
    let kinds: Vec<_> = EFFECTS.iter().map(|spec| spec.kind).collect();
    kinds.join(" or ")
}
