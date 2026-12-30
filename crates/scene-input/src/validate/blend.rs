//! `blendMode`: of a layer, of a paint in a list of fills, and of a shadow.
use crate::error::*;
use fagent_layout::BlendMode;
use serde_json::Value;

/// What Figma and others call a mode, or have besides those of CSS, in the form that [`spelled`] gives.
const OTHERS: &[(&str, &str)] = &[
    ("linear-dodge", PLUS_LIGHTER),
    ("lighter", PLUS_LIGHTER),
    ("add", PLUS_LIGHTER),
    ("plus-darker", NO_PLUS_DARKER),
    ("linear-burn", NO_PLUS_DARKER),
    ("pass-through", "Leave it out for pass through: a frame without a mode is no group, and what is in it blends with what is behind the frame"),
];
const PLUS_LIGHTER: &str = "Did you mean 'plus-lighter'?";
const NO_PLUS_DARKER: &str =
    "Neither browsers nor this renderer have Figma's plus darker; 'color-burn' comes close";

/// Checks the mode at `field`.
pub(super) fn blend_mode(v: &Value, field: &str) -> Result<()> {
    let names = BlendMode::ALL.map(|(name, _)| name);
    let written = v.as_str().unwrap_or_default();
    if names.contains(&written) {
        return Ok(());
    }
    let spelled = spelled(written);
    let meant = names.iter().find(|name| **name == spelled);
    let hint = match (meant, OTHERS.iter().find(|(name, _)| *name == spelled)) {
        (Some(name), _) => format!(". Did you mean '{name}'?"),
        (None, Some((_, hint))) => format!(". {hint}"),
        (None, None) => String::new(),
    };
    let message = format!("A blend mode is one of {}{hint}", names.join(", "));
    Err(StorageError::validation(field, &message))
}

/// `COLOR_BURN`, `Color burn` and `colorBurn` as `color-burn`.
fn spelled(name: &str) -> String {
    let mut out = String::new();
    let mut small = false;
    for c in name.trim().chars() {
        if matches!(c, ' ' | '_' | '-') {
            out.push('-');
        } else {
            if c.is_ascii_uppercase() && small {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        }
        small = c.is_ascii_lowercase();
    }
    out
}
