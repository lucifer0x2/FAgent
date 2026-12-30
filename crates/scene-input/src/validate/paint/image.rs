//! An image as a paint: an asset, how it is placed in the box, and which part of it.
use super::super::{missing, scope::Resolver, values::*};
use crate::{error::*, IMAGE_FITS};
use serde_json::{Map, Value};

impl Resolver<'_> {
    /// Checks the asset, which only the project knows, and resolves the scale.
    pub(super) fn resolve_image(&self, value: &Value, field: &str) -> Result<Value> {
        let mut resolved = value.clone();
        if let Some(id) = value.get("assetId").and_then(Value::as_str) {
            let at = |mut e: StorageError| {
                e.field = Some(format!("{field}.assetId"));
                e
            };
            let asset = self
                .lookup
                .asset(id)
                .ok_or_else(|| at(missing::asset(id)))?;
            if !asset.media_type.starts_with("image/") {
                let message = "An image paint requires an image asset";
                return Err(at(StorageError::validation("assetId", message)));
            }
        }
        if let Some(scale) = resolved.get_mut("scale").filter(|scale| scale.is_object()) {
            *scale = self.resolve_value(scale, "number").map_err(|mut e| {
                e.field = Some(format!("{field}.scale"));
                e
            })?;
        }
        if let Some(adjust) = resolved.get_mut("adjust") {
            self.resolve_adjust(adjust, &format!("{field}.adjust"))?;
        }
        Ok(resolved)
    }
}

/// `o` is an image and has only keys that it takes.
pub(super) fn check(o: &Map<String, Value>, field: &str) -> Result<()> {
    let bad =
        |key: &str, message: &str| StorageError::validation(&format!("{field}.{key}"), message);
    let named = o.get("assetId").and_then(Value::as_str);
    if named.is_none_or(str::is_empty) {
        let message =
            "An image paint needs the assetId of an image asset (import_asset, list_assets)";
        return Err(bad("assetId", message));
    }
    let tiles = match o.get("fit").map(Value::as_str) {
        None => false,
        Some(Some("tile")) => true,
        Some(Some(fit)) if IMAGE_FITS.contains(&fit) => false,
        _ => {
            let message = "An image paint's fit is cover (default: fills the box, cropped), contain (whole image), fit (stretched) or tile (repeated)";
            return Err(bad("fit", message));
        }
    };
    if let Some(crop) = o.get("crop") {
        if tiles {
            return Err(bad(
                "crop",
                "Tiles repeat the whole image; crop needs another fit",
            ));
        }
        super::super::crop::check(crop, &format!("{field}.crop"))?;
    }
    if let Some(adjust) = o.get("adjust") {
        super::super::adjust::check(adjust, &format!("{field}.adjust"))?;
    }
    if let Some(scale) = o.get("scale") {
        if !tiles {
            return Err(bad(
                "scale",
                "Only tiles have a scale; it needs fit \"tile\"",
            ));
        }
        number(scale, 0.01, 100., &format!("{field}.scale"))?;
    }
    Ok(())
}
