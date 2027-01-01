//! The geometry of `vector` nodes (Task 61), apart from scenes, layout and painters: a strict
//! parser for SVG path data ([`scan`]), the limits of a node ([`limits`]), the view box and where
//! it goes ([`ViewBox`]), and outlines ready to fill ([`Outline`]); what several shapes cover together
//! ([`join`]), and a path as the way that a text takes ([`Track`]). Also the outline of boxes with
//! round and smoothed corners ([`Corners`]), which every painter shares.
//!
//! Path data comes from outside. Nothing here panics on it, gives a number that is not finite, or
//! does work that the limits do not bound.
mod coarse;
mod corners;
mod dash;
mod dots;
pub mod join;
mod joints;
pub mod limits;
mod lines;
mod outline;
mod scan;
mod taper;
#[cfg(test)]
mod tests;
mod track;
mod view_box;

pub use coarse::directions;
pub use corners::{Corners, Radii, Sliver};
pub use dash::{Dashes, MAX_LENGTHS};
pub use join::{Joined, Op};
pub use kurbo;
pub use lines::flatten;
pub use outline::{ink, Budget, Outline, StrokeStyle, MITER_LIMIT};
pub use scan::{scan, scan_node, Expected, NodeError, Path, PathError};
pub use track::Track;
pub use view_box::ViewBox;
