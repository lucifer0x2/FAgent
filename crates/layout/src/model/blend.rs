//! How a layer, a paint of a list or a shadow is put on what is there: the blend modes of CSS.
use serde::{Deserialize, Serialize};

/// `mix-blend-mode`; the names are those of CSS. Figma's "plus darker" is none of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    PlusLighter,
}

impl BlendMode {
    pub const ALL: [(&'static str, Self); 17] = [
        ("normal", Self::Normal),
        ("multiply", Self::Multiply),
        ("screen", Self::Screen),
        ("overlay", Self::Overlay),
        ("darken", Self::Darken),
        ("lighten", Self::Lighten),
        ("color-dodge", Self::ColorDodge),
        ("color-burn", Self::ColorBurn),
        ("hard-light", Self::HardLight),
        ("soft-light", Self::SoftLight),
        ("difference", Self::Difference),
        ("exclusion", Self::Exclusion),
        ("hue", Self::Hue),
        ("saturation", Self::Saturation),
        ("color", Self::Color),
        ("luminosity", Self::Luminosity),
        ("plus-lighter", Self::PlusLighter),
    ];

    /// As good as none: what has it is just put over what is there.
    pub fn is_normal(&self) -> bool {
        *self == Self::Normal
    }

    /// Its name in CSS and in scenes.
    pub fn name(self) -> &'static str {
        Self::ALL[self as usize].0
    }
}
