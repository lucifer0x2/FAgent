//! The geometry of `vector` nodes (Task 61), apart from scenes, layout and painters: a strict
//! parser for SVG path data ([`scan`]), the limits of a node ([`limits`]), the view box and where
//! it goes ([`ViewBox`]), and outlines ready to fill ([`Outline`]).
//!
//! Path data comes from outside. Nothing here panics on it, gives a number that is not finite, or
//! does work that the limits do not bound.
mod coarse;
mod dots;
mod joints;
pub mod limits;
mod lines;
mod outline;
mod scan;
#[cfg(test)]
mod tests;
mod view_box;

pub use kurbo;
pub use lines::flatten;
pub use outline::{ink, Budget, Outline, StrokeStyle};
pub use scan::{scan, scan_node, Expected, NodeError, Path, PathError};
pub use view_box::ViewBox;
