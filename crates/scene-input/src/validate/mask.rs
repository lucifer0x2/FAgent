//! `mask`, a paint that a layer is seen through, and `isMask`, which makes a layer the mask of the
//! siblings after it.
use super::{paint::check_paint, scope::Resolver};
use crate::error::*;
use serde_json::Value;

/// Paints of other places. Their alpha is that of a texture or of another node, which only fills take.
const FILLS_ONLY: &[&str] = &["noise", "pattern", "mesh"];

/// In an override it takes away the mask of the component.
const NONE: &str = "none";

impl Resolver<'_> {
    pub(super) fn resolve_mask(&self, v: &mut Value) -> Result<()> {
        if v != NONE && !v.is_array() {
            *v = self.resolve_paint(v, "mask")?;
        }
        Ok(())
    }
}

pub(super) fn mask(v: &Value) -> Result<()> {
    let bad = |message: &str| Err(StorageError::validation("mask", message));
    if v == NONE {
        return Ok(());
    }
    if v.is_array() {
        return bad(
            "A mask is one paint, seen through its alpha; a list needs a layer with isMask",
        );
    }
    if let Some(kind) = v["type"].as_str().filter(|kind| FILLS_ONLY.contains(kind)) {
        let message = format!("A mask is a color, a gradient or an image, no {kind}; give that as the fill of a layer with isMask");
        return Err(StorageError::validation("mask.type", &message));
    }
    check_paint(v, "mask")
}

pub(super) fn is_mask(v: &Value) -> Result<()> {
    let name = v.as_str().unwrap_or_default().to_ascii_lowercase();
    let hint = match name.as_str() {
        _ if v.is_boolean() || v == "alpha" || v == "luminance" => return Ok(()),
        "alpha" | "luminance" => format!(". Did you mean '{name}'?"),
        "vector" | "outline" => ". For Figma's vector mask give the layer an opaque fill".into(),
        _ => String::new(),
    };
    let message =
        format!("isMask is true or \"alpha\" (by its alpha), \"luminance\" (by its brightness) or false{hint}");
    Err(StorageError::validation("isMask", &message))
}
