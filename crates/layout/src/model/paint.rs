//! What a surface is painted with, all references resolved. A solid keeps its historical string
//! representation. Fills use it now; a stroke or a mask that takes more than a color uses the
//! same type, and every kind of paint has its shape and its limits in a file below this one.
use crate::util::err;
use serde::Serialize;
mod fills;
mod gradient;
mod image;
mod made;
mod written;
pub use fills::{Fill, Fills};
pub use gradient::{Gradient, Radius, Run, Stop};
pub use image::{ImagePaint, PaintFit};
pub use made::{
    GRAIN, MAX_GAP, MAX_MESH_POINTS, MAX_NOISE_COLORS, MadePaint, MeshPoint, PatternOffset,
};

/// Most fills one node takes. Where its bottom one is not in the scene's `fill`, so many are in
/// `extraFills`.
pub const MAX_FILLS: usize = 8;

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Paint {
    Solid(String),
    Gradient(Gradient),
    Image(ImagePaint),
    Made(MadePaint),
}
impl From<&str> for Paint {
    fn from(v: &str) -> Self {
        Self::Solid(v.into())
    }
}
impl From<String> for Paint {
    fn from(v: String) -> Self {
        Self::Solid(v)
    }
}
impl Paint {
    pub fn as_solid(&self) -> &str {
        match self {
            Self::Solid(s) => s,
            _ => "transparent",
        }
    }
    /// The stops of a gradient; none for another paint.
    pub fn stops(&self) -> &[Stop] {
        match self {
            Self::Solid(_) | Self::Image(_) | Self::Made(_) => &[],
            Self::Gradient(g) => g.stops(),
        }
    }
    /// Whether it is as large as what it is placed in: an image but for tiles, and a mesh. For a fill that is the box
    /// of the node, for a stroke all that it may cover. Other paints are placed in the box of the node for both.
    pub fn is_stretched(&self) -> bool {
        match self {
            Self::Image(image) => image.fit != PaintFit::Tile,
            Self::Made(made) => matches!(made, MadePaint::Mesh { .. }),
            Self::Solid(_) | Self::Gradient(_) => false,
        }
    }
    /// The asset whose image it paints with.
    pub fn asset_id(&self) -> Option<&str> {
        match self {
            Self::Image(image) => Some(&image.asset_id),
            _ => None,
        }
    }
    pub(crate) fn check(&self) -> Result<(), super::LayoutError> {
        let valid = match self {
            Self::Solid(s) => solid(s) || s == "transparent",
            Self::Gradient(g) => g.valid(),
            Self::Image(image) => image.valid(),
            Self::Made(made) => made.valid(),
        };
        if valid {
            Ok(())
        } else {
            Err(err(
                "Invalid paint; gradients require 2..16 ordered color stops, images an asset, patterns a node",
            ))
        }
    }
}
pub(crate) fn solid(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|h| {
        [3, 4, 6, 8].contains(&h.len()) && h.bytes().all(|b| b.is_ascii_hexdigit())
    })
}
