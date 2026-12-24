//! macOS: the `Accessory` activation policy while the window is hidden (no Dock icon, the
//! menu-bar item stays), `Regular` again when it is shown; and the window's own title bar, over
//! which the app draws its tab bar.
use objc2::{rc::Retained, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSView, NSWindow, NSWindowButton,
};
use winit::{
    event_loop::EventLoopBuilder,
    platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS, WindowAttributesExtMacOS},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Window, WindowAttributes},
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

/// The content reaches under a transparent title bar; its three buttons stay.
pub fn own_title_bar(attributes: WindowAttributes) -> WindowAttributes {
    attributes
        .with_titlebar_transparent(true)
        .with_title_hidden(true)
        .with_fullsize_content_view(true)
}

/// Puts the close, minimize and zoom buttons `left` points from the window's edge and in the
/// middle of a bar `height` points high. AppKit puts them back when it lays the title bar out
/// (resizing, leaving full screen), so this runs before every frame; it does nothing when they
/// are in place.
pub fn place_buttons(window: &Window, left: f64, height: f64) {
    let Some(window) = ns_window(window) else {
        return;
    };
    let buttons = [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ]
    .map(|button| window.standardWindowButton(button));
    let [Some(close), Some(_), Some(_)] = &buttons else {
        return;
    };
    // The buttons' parent is the title bar, inside a container at the top of the window.
    // SAFETY: both are read on the main thread and kept alive by the window.
    let bar = unsafe { close.superview() };
    let container = bar.and_then(|bar| unsafe { bar.superview() });
    let Some(container) = container else {
        return;
    };
    let mut frame = container.frame();
    let top = window.frame().size.height;
    if frame.size.height != height || frame.origin.y != top - height {
        frame.size.height = height;
        frame.origin.y = top - height;
        container.setFrame(frame);
    }
    let first = close.frame().origin.x;
    for button in buttons.iter().flatten() {
        let mut at = button.frame().origin;
        let wanted = (
            left + at.x - first,
            ((height - button.frame().size.height) / 2.0).round(),
        );
        if (at.x, at.y) != wanted {
            (at.x, at.y) = wanted;
            button.setFrameOrigin(at);
        }
    }
}

fn ns_window(window: &Window) -> Option<Retained<NSWindow>> {
    MainThreadMarker::new()?;
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // SAFETY: winit's handle is its live `NSView`, used here on the main thread only.
    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    view.window()
}
