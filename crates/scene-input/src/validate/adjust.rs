//! `adjust`: the sliders of an image, on image nodes and in image paints.
use super::{scope::Resolver, values::*};
use crate::error::*;
use fagent_layout::Adjust;
use serde_json::Value;

/// What others call a slider, in the form of the first of its letters.
const OTHERS: &[(&str, &str)] = &[
    ("brightness", "exposure"),
    ("lightness", "exposure"),
    ("vibrance", "saturation"),
    ("grayscale", "saturation: -1"),
    ("greyscale", "saturation: -1"),
    ("warmth", "temperature"),
    ("temp", "temperature"),
    ("hue", "tint"),
    ("highlight", "highlights"),
    ("shadow", "shadows"),
];

impl Resolver<'_> {
    /// Puts numbers in the place of number tokens; `field` is the property.
    pub(super) fn resolve_adjust(&self, adjust: &mut Value, field: &str) -> Result<()> {
        for (key, v) in adjust.as_object_mut().into_iter().flatten() {
            if v.is_object() {
                *v = self.resolve_value(v, "number").map_err(|mut e| {
                    e.field = Some(format!("{field}.{key}"));
                    e
                })?;
            }
        }
        Ok(())
    }
}

pub(super) fn check(v: &Value, field: &str) -> Result<()> {
    let sliders = || Adjust::KEYS.join(", ");
    let sliders_of = v.as_object().ok_or_else(|| {
        let message = format!(
            "Adjustments are an object with any of {}, each -1..1",
            sliders()
        );
        StorageError::validation(field, &message)
    })?;
    for (key, v) in sliders_of {
        let place = format!("{field}.{key}");
        if !Adjust::KEYS.contains(&key.as_str()) {
            let other = OTHERS
                .iter()
                .find(|(name, _)| key.eq_ignore_ascii_case(name));
            let hint = other.map_or(String::new(), |(_, own)| format!(". Did you mean '{own}'?"));
            let message = format!("An image has the adjustments {}{hint}", sliders());
            return Err(StorageError::validation(&place, &message));
        }
        number(v, -1., 1., &place)?;
    }
    Ok(())
}
