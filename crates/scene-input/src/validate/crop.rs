//! The part of an image that a node or a paint shows.
use super::values::number;
use crate::error::*;
use serde_json::Value;

pub(super) fn check(value: &Value, field: &str) -> Result<()> {
    let crop = value
        .as_object()
        .ok_or_else(|| StorageError::validation(field, "Crop must be an object"))?;
    if crop.len() != 4 {
        return Err(StorageError::validation(
            field,
            "Crop requires normalized x, y, width and height",
        ));
    }
    for key in ["x", "y", "width", "height"] {
        number(
            crop.get(key).unwrap_or(&Value::Null),
            if key == "width" || key == "height" {
                0.000001
            } else {
                0.
            },
            1.,
            field,
        )?;
    }
    if crop["x"].as_f64().unwrap() + crop["width"].as_f64().unwrap() > 1.
        || crop["y"].as_f64().unwrap() + crop["height"].as_f64().unwrap() > 1.
    {
        return Err(StorageError::validation(
            field,
            "Normalized crop must stay inside the source image",
        ));
    }
    Ok(())
}
