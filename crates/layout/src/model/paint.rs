//! What a surface is painted with, all references resolved. A solid keeps its historical string
//! representation. Fills use it now; a stroke or a mask that takes more than a color uses the
//! same type, and every kind of paint has its shape and its limits in a file below this one.
use crate::util::err;
use serde::Serialize;
mod gradient;
mod image;
mod written;
pub use gradient::{Gradient, Radius, Run, Stop};
pub use image::{ImagePaint, PaintFit};

/// Most fills one node takes: the scene's `fill` and up to 7 `extraFills`.
pub const MAX_FILLS: usize = 8;

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Paint {
    Solid(String),
    Gradient(Gradient),
    Image(ImagePaint),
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
            Self::Solid(_) | Self::Image(_) => &[],
            Self::Gradient(g) => g.stops(),
        }
    }
    /// The asset whose image it paints with.
    pub fn asset_id(&self) -> Option<&str> {
        match self {
            Self::Image(image) => Some(&image.asset_id),
            _ => None,
        }
    }
    /// The `fill` and `extraFills` that a box with this fill has in a scene. The Canvas2D painter
    /// reads `fill` alone and draws any object there as one of the first two gradients, so a paint
    /// it does not know goes on top of a transparent `fill`: it draws nothing for that, and the
    /// scene says so (`CANVAS_NOT_DRAWN`).
    pub fn scene(&self) -> (Self, Vec<Self>) {
        let plain = match self {
            Self::Solid(_) => true,
            Self::Gradient(g) => g.is_plain(),
            Self::Image(_) => false,
        };
        match plain {
            true => (self.clone(), Vec::new()),
            false => ("transparent".into(), vec![self.clone()]),
        }
    }
    pub(crate) fn check(&self, text: bool) -> Result<(), super::LayoutError> {
        let valid = match self {
            Self::Solid(s) => solid(s) || s == "transparent",
            Self::Gradient(g) => !text && g.valid(),
            Self::Image(image) => !text && image.valid(),
        };
        if valid {
            Ok(())
        } else {
            Err(err(
                "Invalid fill; other than solid ones require a box, gradients 2..16 ordered color stops, images an asset",
            ))
        }
    }
}
pub(super) fn solid(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|h| {
        [3, 4, 6, 8].contains(&h.len()) && h.bytes().all(|b| b.is_ascii_hexdigit())
    })
}
