//! macOS: the `Accessory` activation policy while the window is hidden (no Dock icon, the
//! menu-bar item stays), `Regular` again when it is shown; the window's own title bar, over which
//! the app draws its tab bar; and the system's font.
use egui::epaint::text::Blob;
use memmap2::Mmap;
use objc2::{
    ffi,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
    sel, AnyThread, MainThreadMarker,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSImage, NSView, NSWindow, NSWindowButton,
};
use objc2_foundation::NSData;
use std::{fs::File, sync::Arc};
use tray_icon::{Icon, TrayIconBuilder};
use winit::{
    event_loop::EventLoopBuilder,
    platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS, WindowAttributesExtMacOS},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Window, WindowAttributes},
};

/// Schedules the calling thread like the window's, which waits for it: by default other threads
/// have less of a claim to the fast cores.
pub fn with_the_window() {
    // In libSystem, which every program is linked to.
    extern "C" {
        fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
    }
    const USER_INTERACTIVE: u32 = 0x21;
    // SAFETY: declared as in <pthread/qos.h>. It only concerns this thread, and an error leaves
    // everything as it was.
    unsafe { pthread_set_qos_class_self_np(USER_INTERACTIVE, 0) };
}

/// A template image: the system draws it in the menu bar's color.
pub fn tray_icon(tray: TrayIconBuilder, icon: Icon) -> TrayIconBuilder {
    tray.with_icon_templated(icon)
}

/// San Francisco, which browsers show for `-apple-system`: a variable font with weights and
/// optical sizes. Mapped, not read: it has 8 MB, of which the UI needs a few glyphs.
pub fn ui_font() -> Option<Blob> {
    let file = File::open("/System/Library/Fonts/SFNS.ttf").ok()?;
    // SAFETY: the file is on the sealed, read-only system volume, so nothing changes it.
    let font = unsafe { Mmap::map(&file) }.ok()?;
    Some(Arc::new(font))
}

/// The space between letters that San Francisco asks for at a size, in points: its `trak` table,
/// which the system and browsers apply and egui does not.
pub fn ui_tracking(size: f32) -> f32 {
    // Size and 1/2048 em.
    const TRACK: [(f32, f32); 12] = [
        (10.0, 24.0),
        (11.0, 12.0),
        (12.0, 0.0),
        (13.0, -12.0),
        (14.0, -22.0),
        (15.0, -32.0),
        (16.0, -40.0),
        (17.0, -52.0),
        (20.0, -46.0),
        (22.0, -24.0),
        (24.0, 6.0),
        (28.0, 28.0),
    ];
    let above = TRACK.partition_point(|entry| entry.0 < size);
    let units = match (above.checked_sub(1).map(|i| TRACK[i]), TRACK.get(above)) {
        (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (size - a.0) / (b.0 - a.0),
        (Some(end), None) => end.1,
        (None, _) => TRACK[0].1,
    };
    units / 2048.0 * size
}

/// Starts without a Dock icon and without taking the focus from the app in front.
pub fn start_hidden<T>(builder: &mut EventLoopBuilder<T>) {
    builder
        .with_activation_policy(ActivationPolicy::Accessory)
        .with_activate_ignoring_other_apps(false);
}

/// The icon in the Dock and the app switcher. An app without a bundle has none of its own, and one
/// that was hidden gets a new tile in the Dock: `app::dock` says when to call it. It takes 5 ms
/// with 256 pixels, the most that either shows, and 60 to 90 with 1024.
pub fn show_app_icon() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    if let Some(image) = app_icon() {
        // SAFETY: AppKit's documentation has it copy an image it is given.
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
    }
}

fn app_icon() -> Option<Retained<NSImage>> {
    let png = include_bytes!("../../assets/app-icon/app-icon-256.png");
    NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png))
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
    let app = NSApplication::sharedApplication(mtm);
    // It also says no when there is nothing to change.
    if !app.setActivationPolicy(policy) && app.activationPolicy() != policy {
        eprintln!("activation policy: still {:?}", app.activationPolicy());
    }
}

/// The content reaches under a transparent title bar; its three buttons stay.
pub fn own_title_bar(attributes: WindowAttributes) -> WindowAttributes {
    attributes
        .with_titlebar_transparent(true)
        .with_title_hidden(true)
        .with_fullsize_content_view(true)
}

/// Leaves every press in the bar to the app. AppKit gives the window server the upper 32 points
/// of a window as a place to drag it by, except where a view says that a press on it does not
/// move the window; the server then moves it without asking, also from under a button. winit's
/// view does not say so, and `setMovable(false)` would keep the system from placing the window as
/// well. `Window::drag_window` still works. Call it before the window is shown.
pub fn keep_presses(window: &Window) {
    if let Some(view) = ns_view(window) {
        refuse_window_moves(view.class());
    }
}

fn refuse_window_moves(class: &AnyClass) {
    extern "C-unwind" fn no(_: &AnyObject, _: Sel) -> Bool {
        Bool::NO
    }
    let selector = sel!(mouseDownCanMoveWindow);
    let Some(inherited) = class.instance_method(selector) else {
        return;
    };
    let method: extern "C-unwind" fn(&AnyObject, Sel) -> Bool = no;
    // SAFETY: `no` has the signature of the method it overrides, whose encoding is passed on.
    // Adding does nothing if the class has its own answer.
    unsafe {
        let method =
            std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> Bool, Imp>(method);
        let types = ffi::method_getTypeEncoding(inherited);
        ffi::class_addMethod(
            std::ptr::from_ref(class).cast_mut(),
            selector,
            method,
            types,
        );
    }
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

pub(super) fn ns_window(window: &Window) -> Option<Retained<NSWindow>> {
    ns_view(window)?.window()
}

pub(super) fn ns_view(window: &Window) -> Option<&NSView> {
    MainThreadMarker::new()?;
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // SAFETY: winit's handle is its live `NSView`, used here on the main thread only.
    Some(unsafe { handle.ns_view.cast().as_ref() })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_system_reads_the_app_icon() {
        let size = super::app_icon().expect("an image").size();
        assert_eq!((size.width, size.height), (256.0, 256.0));
    }
}
