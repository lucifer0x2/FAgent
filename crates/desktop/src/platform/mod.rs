//! Platform-specific calls, each behind `cfg(target_os)`; other targets get no-ops.
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{set_hidden, start_hidden};

/// No dock/taskbar change outside macOS.
#[cfg(not(target_os = "macos"))]
pub fn set_hidden(_hidden: bool) {}

#[cfg(not(target_os = "macos"))]
pub fn start_hidden<T>(_builder: &mut winit::event_loop::EventLoopBuilder<T>) {}
