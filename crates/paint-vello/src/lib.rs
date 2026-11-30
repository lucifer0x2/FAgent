//! scene-3 recorded for Vello (Task 29 P0, Task 34 export). One encoder serves both
//! `vello_cpu` (export, parity reference, no-GPU fallback) and `vello_gpu`
//! (WebGPU with WebGL2 fallback), through the small [`Painter`] trait.
mod color;
mod cull;
mod dash;
mod encode;
#[cfg(feature = "export")]
pub mod export;
mod geometry;
#[cfg(feature = "gpu")]
mod gpu;
mod groups;
mod lod;
mod painter;
mod prepared;
mod resources;
pub mod shadow;
mod stroke;
mod text;
mod text_cache;
mod text_lod;

pub use encode::{
    encode, encode_nodes, encode_prepared, EncodeOptions, EncodeStats, PaintScene, Prepared,
    Provenance, Viewport,
};
#[cfg(feature = "gpu")]
pub use gpu::{GpuPainter, GpuText};
pub use lod::StandIn;
pub use painter::{Glyph, GlyphRun, Painter};
#[cfg(feature = "cpu")]
pub use resources::pixmap_source;
pub use resources::{Image, Resources};
pub use shadow::Shadows;
pub use text_cache::{TextCache, TextCacheStats, TEXT_CACHE_MAX_BYTES, TEXT_CACHE_MAX_ENTRIES};
pub use text_lod::{
    band_index, band_scale, ppem_snap_factor, snap_ppem, Large, Small, TextLod,
    BAND_FLATTEN_TOLERANCE,
};
pub use vello_common;
#[cfg(all(test, feature = "cpu"))]
mod dash_tests;
#[cfg(all(test, feature = "export"))]
mod export_tests;
#[cfg(all(test, feature = "cpu"))]
mod groups_tests;
#[cfg(all(test, feature = "cpu"))]
mod lod_edge_tests;
#[cfg(all(test, feature = "cpu"))]
mod lod_tests;
#[cfg(all(test, feature = "cpu"))]
mod prepared_tests;
#[cfg(all(test, feature = "cpu"))]
mod tests;
#[cfg(all(test, feature = "cpu"))]
mod text_lod_tests;
