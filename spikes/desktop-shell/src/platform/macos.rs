//! macOS: the `Accessory` activation policy while the window is hidden (no Dock icon,
//! the menu-bar item stays), `Regular` again when it is shown.
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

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
