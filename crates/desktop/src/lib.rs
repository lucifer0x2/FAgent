//! FAgent desktop: the native viewer with an optional in-process server. Modes, settings and
//! limits: `docs/DESKTOP.md`; design and acceptance: `tasks/47-native-desktop-app.md`.
//!
//! - `source`, `service`, `backend`: where the data comes from and what runs behind the viewer;
//! - `covers`, `recent`: what the project library shows besides the list;
//! - `memory`: the projects in RAM, as the status bar shows them;
//! - `agents`: FAgent as an MCP server in Claude Code and Codex, for the settings page;
//! - `selected`: what an agent hears of the selection;
//! - `board`, `layers`, `tab`: one open project, free of GPU and window types;
//! - `guard`, `opening`: a panic that stays in the tab it happened in, and a project that ended
//!   the last run;
//! - `render`, `ui`, `core`: drawing, the egui shell and the state behind it; `mark`: the FAgent mark;
//! - `app`, `pace`, `pointer`, `scroll`, `tray`, `platform`, `instance`: the window and its life on the desktop.
pub mod agents;
pub mod app;
pub mod backend;
pub mod board;
pub mod core;
pub mod covers;
mod files;
pub mod guard;
#[cfg(test)]
mod hunt_tests;
pub mod instance;
mod lately;
pub mod layers;
pub mod lod;
pub mod login;
mod mark;
pub mod memory;
pub mod opening;
pub mod pace;
pub mod paths;
mod platform;
mod pointer;
pub mod recent;
pub mod render;
mod scroll;
pub mod secrets;
pub mod selected;
pub mod service;
pub mod session;
pub mod settings;
pub mod source;
pub mod tab;
mod tray;
pub mod ui;
