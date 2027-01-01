//! scene-3 recorded for Vello (Task 29 P0, Task 34 export). One encoder serves both
//! `vello_cpu` (export, parity reference, no-GPU fallback) and `vello_gpu`
//! (WebGPU with WebGL2 fallback), through the small [`Painter`] trait.
mod adjust;
mod blend;
mod card;
mod color;
mod contour;
mod cull;
mod dash;
pub mod decoration;
mod direct;
mod effects;
mod encode;
#[cfg(feature = "export")]
pub mod export;
mod geometry;
#[cfg(feature = "gpu")]
mod gpu;
mod groups;
mod image;
mod lines;
mod lod;
mod made;
mod mask;
mod missing;
mod outlines;
mod paint;
mod painter;
mod prepared;
mod resources;
pub mod shadow;
mod shaped;
mod stroke;
mod text;
mod text_path;
mod turns;
mod typeface;
mod vector;

#[cfg(feature = "cpu")]
pub use adjust::copy_side;
pub use adjust::{adjust, asset_of, image_keys};
pub use card::{card, CardShadow};
/// How the corners of a node's box are cut, for what is drawn along them outside of a scene.
pub use fagent_vector::Corners;

pub use encode::{
    encode, encode_nodes, encode_prepared, EncodeOptions, EncodeStats, PaintScene, Prepared,
    Provenance, Viewport,
};
#[cfg(feature = "gpu")]
pub use gpu::{GpuPainter, GpuText};
pub use lines::Lines;
pub use lod::StandIn;
pub use made::{shelf_id, Bin, Keep, Making, Shelf};
#[cfg(feature = "cpu")]
pub use made::{shrunk, small_copy, CpuShelf, Room, Wanted};
pub use outlines::{Outline, Outlines};
pub use painter::{Glyph, GlyphRun, Painter};
#[cfg(feature = "cpu")]
pub use resources::{pixmap_source, Sources};
pub use resources::{Image, Resources};
pub use shadow::Shadows;
pub use vello_common;
#[cfg(all(test, feature = "cpu"))]
mod blend_tests;
#[cfg(all(test, feature = "cpu"))]
mod dash_tests;
#[cfg(all(test, feature = "cpu"))]
mod direct_case_tests;
#[cfg(all(test, feature = "cpu"))]
mod direct_random_tests;
#[cfg(all(test, feature = "cpu"))]
mod direct_tests;
#[cfg(all(test, feature = "export"))]
mod export_tests;
#[cfg(all(test, feature = "cpu"))]
mod filled_tests;
#[cfg(all(test, feature = "cpu"))]
mod gentle_curve_tests;
#[cfg(all(test, feature = "cpu"))]
mod groups_tests;
#[cfg(all(test, feature = "cpu"))]
mod lod_edge_tests;
#[cfg(all(test, feature = "cpu"))]
mod lod_tests;
#[cfg(all(test, feature = "cpu"))]
mod made_tests;
#[cfg(all(test, feature = "cpu"))]
mod mask_tests;
#[cfg(all(test, feature = "cpu"))]
mod nesting_tests;
#[cfg(all(test, feature = "cpu"))]
mod ordered_tests;
#[cfg(all(test, feature = "cpu"))]
mod prepared_tests;
#[cfg(test)]
mod shaped_tests;
#[cfg(all(test, feature = "cpu"))]
mod strokes_tests;
#[cfg(all(test, feature = "cpu"))]
mod tall_text_tests;
#[cfg(all(test, feature = "cpu"))]
mod tests;
#[cfg(all(test, feature = "cpu"))]
mod turn_tests;
