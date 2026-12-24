//! FAgent desktop: the native viewer with an optional in-process server. Modes, settings and
//! limits: `docs/DESKTOP.md`; design and acceptance: `tasks/47-native-desktop-app.md`.
mod files;
pub mod lod;
pub mod paths;
pub mod secrets;
pub mod service;
pub mod settings;
pub mod source;
