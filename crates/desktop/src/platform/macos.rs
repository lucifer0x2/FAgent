//! macOS: the `Accessory` activation policy while the window is hidden (no Dock icon,
//! the menu-bar item stays), `Regular` again when it is shown.
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use winit::{
    event_loop::EventLoopBuilder,
    platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS},
};

/// Starts without a Dock icon and without taking the focus from the app in front.
pub fn start_hidden<T>(builder: &mut EventLoopBuilder<T>) {
    builder
        .with_activation_policy(ActivationPolicy::Accessory)
        .with_activate_ignoring_other_apps(false);
}

pub fn set_hidden(hidden: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let policy = if hidden {
        NSApplicationActivationPolicy::Accessory
    } else {
        NSApplicationActivationPolicy::Regular
    };
    let _ = NSApplication::sharedApplication(mtm).setActivationPolicy(policy);
}
