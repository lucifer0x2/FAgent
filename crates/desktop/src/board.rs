//! One project as the viewer shows it: the parsed document, where its frames sit on the board,
//! the camera, and the loader that fills the engine model.
mod camera;
mod document;
mod layout;
mod loader;
mod motion;
mod registry;

pub use camera::{Area, Camera};
pub use document::{Document, FrameSpec, Node, Page};
pub use layout::{fit_frame_board, Arrange, Board};
pub use loader::{Loader, Pass, Resource, ResourceKind};
pub use motion::Motion;
pub use registry::Registry;
