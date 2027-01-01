//! Platform-specific calls, each behind `cfg(target_os)`; other targets get no-ops.
#[cfg(target_os = "macos")]
mod clock;
#[cfg(target_os = "macos")]
mod front;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod reopen;
#[cfg(target_os = "macos")]
pub use clock::ScreenClock;
#[cfg(target_os = "macos")]
pub use front::{is_in_front, pointer};
#[cfg(target_os = "macos")]
pub use macos::{
    keep_presses, own_title_bar, place_buttons, set_hidden, show_app_icon, start_hidden, tray_icon,
    ui_font, ui_tracking, with_the_window,
};
#[cfg(target_os = "macos")]
pub use reopen::on_reopen;

#[cfg(not(target_os = "macos"))]
use winit::window::{Window, WindowAttributes};

/// Elsewhere there is none yet: the window is drawn as soon as a frame is wanted.
#[cfg(not(target_os = "macos"))]
pub enum ScreenClock {}

#[cfg(not(target_os = "macos"))]
impl ScreenClock {
    pub fn new(_window: &Window, _on_beat: impl Fn() -> bool + 'static) -> Option<Self> {
        None
    }

    pub fn start(&self) {
        match *self {}
    }
}

/// Elsewhere a window hears of the pointer only while it is in front.
#[cfg(not(target_os = "macos"))]
pub fn is_in_front(_window: &Window, _at: winit::dpi::PhysicalPosition<f64>) -> bool {
    true
}

#[cfg(not(target_os = "macos"))]
pub fn pointer(_window: &Window) -> Option<winit::dpi::PhysicalPosition<f64>> {
    None
}

/// No dock/taskbar change outside macOS.
#[cfg(not(target_os = "macos"))]
pub fn set_hidden(_hidden: bool) {}

/// Elsewhere the icon comes with the package.
#[cfg(not(target_os = "macos"))]
pub fn show_app_icon() {}

/// Elsewhere opening the app again starts a second process, which asks this one (`instance`).
#[cfg(not(target_os = "macos"))]
pub fn on_reopen(_reopened: impl Fn() + 'static) {}

/// Elsewhere every thread is scheduled like the one of the window.
#[cfg(not(target_os = "macos"))]
pub fn with_the_window() {}

/// Elsewhere the system's title bar stays above the tab bar.
#[cfg(not(target_os = "macos"))]
pub fn own_title_bar(attributes: WindowAttributes) -> WindowAttributes {
    attributes
}

#[cfg(not(target_os = "macos"))]
pub fn keep_presses(_window: &Window) {}

#[cfg(not(target_os = "macos"))]
pub fn place_buttons(_window: &Window, _left: f64, _height: f64) {}
#[cfg(not(target_os = "macos"))]
pub fn start_hidden<T>(_builder: &mut winit::event_loop::EventLoopBuilder<T>) {}

#[cfg(not(target_os = "macos"))]
pub fn ui_tracking(_size: f32) -> f32 {
    0.0
}

/// The bundled font elsewhere.
#[cfg(not(target_os = "macos"))]
pub fn ui_font() -> Option<egui::epaint::text::Blob> {
    None
}

#[cfg(not(target_os = "macos"))]
pub fn tray_icon(
    tray: tray_icon::TrayIconBuilder,
    icon: tray_icon::Icon,
) -> tray_icon::TrayIconBuilder {
    tray.with_icon(icon)
}
