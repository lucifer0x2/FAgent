//! A project image as a paint, placed in the box it fills.
use crate::model::{Adjust, Crop, image_key};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImagePaint {
    #[serde(rename = "type")]
    pub(super) kind: Tag,
    pub asset_id: String,
    pub fit: PaintFit,
    /// The part of the image that is placed, not for tiles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crop: Option<Crop>,
    /// Px per pixel of the image, for tiles.
    #[serde(skip_serializing_if = "is_one")]
    pub scale: f32,
    #[serde(skip_serializing_if = "is_one")]
    pub opacity: f32,
    /// What is done to its pixels. Omitted when nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adjust: Option<Box<Adjust>>,
}

/// Its `type`.
#[derive(Clone, Copy, Debug, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Tag {
    #[default]
    Image,
}

/// The `fit`s of an image node, and tiles from the box's top left corner on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaintFit {
    #[default]
    Cover,
    Contain,
    Fit,
    Tile,
}

impl PaintFit {
    /// Its name, also as an image node's `fit`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cover => "cover",
            Self::Contain => "contain",
            Self::Fit => "fit",
            Self::Tile => "tile",
        }
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde calls it with a reference"
)]
fn is_one(factor: &f32) -> bool {
    *factor == 1.0
}

impl ImagePaint {
    /// Its [`image_key`].
    pub fn key(&self) -> std::borrow::Cow<'_, str> {
        image_key(&self.asset_id, self.adjust.as_deref())
    }
    pub fn valid(&self) -> bool {
        let tiles = self.fit == PaintFit::Tile;
        let crop = self.crop.as_ref().is_none_or(|c| {
            let from = [c.x, c.y].into_iter();
            let size = [c.width, c.height].into_iter();
            !tiles
                && from.clone().all(|v| v.is_finite() && v >= 0.0)
                && size.clone().all(|v| v.is_finite() && v > 0.0)
                && from.zip(size).all(|(from, size)| from + size <= 1.0)
        });
        !self.asset_id.is_empty()
            && crop
            && self.adjust.as_ref().is_none_or(|adjust| adjust.valid())
            && (0.01..=100.0).contains(&self.scale)
            && (tiles || self.scale == 1.0)
            && (0.0..=1.0).contains(&self.opacity)
    }
}
