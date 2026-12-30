//! Paints that Vello has no brush for: grain, another node repeated, and colors that melt into one
//! another. A picture of each is made once ([`crate::Paint::Made`]).
use super::solid;
use serde::{Deserialize, Serialize};

/// Most colors of a noise, and points of a mesh.
pub const MAX_NOISE_COLORS: usize = 3;
pub const MAX_MESH_POINTS: usize = 16;
/// A grain's side, px.
pub const GRAIN: std::ops::RangeInclusive<f32> = 0.5..=100.0;
/// Px between the tiles of a pattern.
pub const MAX_GAP: f32 = 10_000.0;

/// Where a color of a mesh is, in parts of the box, and that color.
pub type MeshPoint = (f32, f32, String);

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum MadePaint {
    /// Square grains over what is below.
    Noise {
        /// Side of a grain, px.
        size: f32,
        /// The share of the places for a grain that have one.
        density: f32,
        /// Each grain has one of them, all as often.
        colors: Vec<String>,
        /// Another one gives other places and colors.
        seed: u32,
    },
    /// The box of another node of the scene, repeated from the top left corner on.
    Pattern {
        node_id: String,
        #[serde(skip_serializing_if = "is_one")]
        scale: f32,
        /// Px between tiles, both ways.
        #[serde(skip_serializing_if = "is_zero")]
        gap: f32,
        #[serde(skip_serializing_if = "Option::is_none")]
        offset: Option<PatternOffset>,
        /// That of the other two is in their colors.
        #[serde(skip_serializing_if = "is_one")]
        opacity: f32,
    },
    /// Every point's color, the more the nearer it is.
    Mesh { points: Vec<MeshPoint> },
}

/// Every other row or column of tiles is half a tile further on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PatternOffset {
    Row,
    Column,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde calls it with a reference"
)]
fn is_one(factor: &f32) -> bool {
    *factor == 1.0
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde calls it with a reference"
)]
fn is_zero(gap: &f32) -> bool {
    *gap == 0.0
}

impl MadePaint {
    pub fn valid(&self) -> bool {
        let part = |v: &f32| (0.0..=1.0).contains(v);
        match self {
            Self::Noise {
                size,
                density,
                colors,
                ..
            } => {
                GRAIN.contains(size)
                    && part(density)
                    && (1..=MAX_NOISE_COLORS).contains(&colors.len())
                    && colors.iter().all(|c| solid(c))
            }
            Self::Pattern {
                node_id,
                scale,
                gap,
                opacity,
                ..
            } => {
                !node_id.is_empty()
                    && (0.01..=100.0).contains(scale)
                    && (0.0..=MAX_GAP).contains(gap)
                    && part(opacity)
            }
            Self::Mesh { points } => {
                (3..=MAX_MESH_POINTS).contains(&points.len())
                    && points
                        .iter()
                        .all(|(x, y, c)| part(x) && part(y) && solid(c))
            }
        }
    }

    /// Those colors, to be changed.
    pub(super) fn colors_mut(&mut self) -> impl Iterator<Item = &mut String> {
        let (noise, points): (&mut [String], &mut [MeshPoint]) = match self {
            Self::Noise { colors, .. } => (colors, &mut []),
            Self::Pattern { .. } => (&mut [], &mut []),
            Self::Mesh { points } => (&mut [], points),
        };
        let points = points.iter_mut().map(|(_, _, color)| color);
        noise.iter_mut().chain(points)
    }

    /// The node it repeats, if it is a pattern.
    pub fn node_id(&self) -> Option<&str> {
        match self {
            Self::Pattern { node_id, .. } => Some(node_id),
            _ => None,
        }
    }

    /// The colors it is written with.
    pub fn colors(&self) -> impl Iterator<Item = &str> {
        let (noise, points): (&[String], &[MeshPoint]) = match self {
            Self::Noise { colors, .. } => (colors, &[]),
            Self::Pattern { .. } => (&[], &[]),
            Self::Mesh { points } => (&[], points),
        };
        let points = points.iter().map(|(_, _, color)| color.as_str());
        noise.iter().map(String::as_str).chain(points)
    }
}
