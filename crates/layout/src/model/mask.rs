//! What a layer is seen through: a paint of its own (`mask`), or a sibling below it (`isMask`).
use super::{Paint, SceneNode};
use serde::{Deserialize, Deserializer, Serialize, de::Error};

/// What of a mask lets the layers over it through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MaskKind {
    /// Its alpha.
    Alpha,
    /// Its [`luminance`], times its alpha.
    Luminance,
}

/// `isMask` as authored: `true` is `"alpha"`, and `false` as good as none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct IsMask(pub Option<MaskKind>);

impl IsMask {
    pub(super) fn is_none(mask: &Option<Self>) -> bool {
        mask.is_none_or(|mask| mask.0.is_none())
    }
}

impl<'de> Deserialize<'de> for IsMask {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        Ok(Self(match serde_json::Value::deserialize(from)? {
            serde_json::Value::Bool(on) => on.then_some(MaskKind::Alpha),
            kind => Some(MaskKind::deserialize(kind).map_err(D::Error::custom)?),
        }))
    }
}

/// As good as no `mask`, for an override that takes away that of its component.
pub(super) fn no_mask(mask: &Option<Paint>) -> bool {
    mask.as_ref().is_none_or(Paint::is_none)
}

impl Paint {
    /// `"none"`, which only a mask can be.
    pub fn is_none(&self) -> bool {
        matches!(self, Self::Solid(color) if color == "none")
    }
}

/// How bright a color is, 0..1, as CSS and SVG have it for masks: of the values as they are, not of
/// the light they stand for. Of premultiplied ones it is the luminance times the alpha.
pub fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

impl SceneNode {
    /// Whether it masks the siblings after it, up to the next that does. One that is hidden is not
    /// there, for them either.
    pub fn masks_siblings(&self) -> bool {
        self.is_mask.is_some() && !self.hidden
    }
}
