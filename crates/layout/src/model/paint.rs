//! What a surface is painted with, all references resolved. A solid keeps its historical string
//! representation. Fills use it now; a stroke or a mask that takes more than a color uses the
//! same type, and every kind of paint has its shape and its limits in a file below this one.
use crate::util::err;
use serde::{Deserialize, Serialize};
mod gradient;
pub use gradient::{Gradient, Radius, Stop};

/// Most fills one node takes: the scene's `fill` and up to 7 `extraFills`.
pub const MAX_FILLS: usize = 8;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Paint {
    Solid(String),
    Gradient(Gradient),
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
    /// The stops of a gradient; none for a solid.
    pub fn stops(&self) -> &[Stop] {
        match self {
            Self::Solid(_) => &[],
            Self::Gradient(g) => g.stops(),
        }
    }
    pub(crate) fn check(&self, text: bool) -> Result<(), super::LayoutError> {
        let valid = match self {
            Self::Solid(s) => solid(s) || s == "transparent",
            Self::Gradient(g) => !text && g.valid(),
        };
        if valid {
            Ok(())
        } else {
            Err(err(
                "Invalid fill; gradients require a box and 2..16 ordered color stops",
            ))
        }
    }
}
pub(super) fn solid(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|h| {
        [3, 4, 6, 8].contains(&h.len()) && h.bytes().all(|b| b.is_ascii_hexdigit())
    })
}
