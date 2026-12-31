//! macOS: whether the window is in front where the pointer is. Mission Control and App Exposé
//! tell nobody that they are open. The system has them in front of every window (the Dock's own
//! windows, which let a question for the window at a point pass), and shows each window as a
//! picture that is smaller than it and elsewhere. So the window is in front where it is the one a
//! press would hit, and while it is shown in its own place and size.
use super::macos::{ns_view, ns_window};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSEvent, NSScreen, NSWindow};
use objc2_core_foundation::{CFDictionary, CFRetained, CFString, CFType, CGRect};
use objc2_core_graphics::{
    kCGWindowBounds, CGRectMakeWithDictionaryRepresentation, CGWindowID,
    CGWindowListCopyWindowInfo, CGWindowListOption,
};
use objc2_foundation::{NSPoint, NSRect};
use winit::{dpi::PhysicalPosition, window::Window};

/// Points by which a window can be shown off its place or size when it has arrived there: the
/// system rounds, and a window that opens overshoots by 2. App Exposé takes some 4% off a window.
const SLACK: f64 = 2.0;

/// Whether the window is what a press at `at` would hit, and stands in its place.
pub fn is_in_front(window: &Window, at: PhysicalPosition<f64>) -> bool {
    let (Some(mtm), Some(view), Some(native)) =
        (MainThreadMarker::new(), ns_view(window), ns_window(window))
    else {
        return true;
    };
    let at = at.to_logical::<f64>(window.scale_factor());
    let at = view.convertPoint_toView(NSPoint::new(at.x, at.y), None);
    let at = native.convertPointToScreen(at);
    let front = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(at, 0, mtm);
    is_in_its_place(&native, mtm) && front == native.windowNumber()
}

/// Where the pointer is in the window, if the window is in front there.
pub fn pointer(window: &Window) -> Option<PhysicalPosition<f64>> {
    let (view, native) = (ns_view(window)?, ns_window(window)?);
    let at = native.convertPointFromScreen(NSEvent::mouseLocation());
    let at = view.convertPoint_fromView(at, None);
    let scale = window.scale_factor();
    let at = PhysicalPosition::new(at.x * scale, at.y * scale);
    is_in_front(window, at).then_some(at)
}

/// The window server hears of a change some milliseconds after AppKit: a window the app has just
/// moved or resized is not in its place yet.
fn is_in_its_place(window: &NSWindow, mtm: MainThreadMarker) -> bool {
    // Both count from a corner of the first screen, the server from the upper one.
    let Some(screen) = NSScreen::screens(mtm).firstObject() else {
        return true;
    };
    // Without an answer the window is taken for what it nearly always is.
    shown(window).is_none_or(|shown| is_same(shown, window.frame(), screen.frame().size.height))
}

fn is_same(shown: CGRect, own: NSRect, screen: f64) -> bool {
    let top = screen - own.origin.y - own.size.height;
    let is_near = |a: f64, b: f64| (a - b).abs() <= SLACK;
    is_near(shown.origin.x, own.origin.x)
        && is_near(shown.origin.y, top)
        && is_near(shown.size.width, own.size.width)
        && is_near(shown.size.height, own.size.height)
}

/// Where the window server shows the window. It needs no permission of the user.
fn shown(window: &NSWindow) -> Option<CGRect> {
    let id = CGWindowID::try_from(window.windowNumber()).ok()?;
    let list = CGWindowListCopyWindowInfo(CGWindowListOption::OptionIncludingWindow, id)?;
    // SAFETY: a list of dictionaries with strings as keys, as the function is documented.
    let list = unsafe { list.cast_unchecked::<CFDictionary<CFString, CFType>>() };
    // SAFETY: a constant of the system.
    let bounds = list.get(0)?.get(unsafe { kCGWindowBounds })?;
    let bounds: CFRetained<CFDictionary> = bounds.downcast().ok()?;
    let mut rect = CGRect::default();
    // SAFETY: `rect` is valid for the call; the dictionary is one made of a CGRect.
    unsafe { CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut rect) }.then_some(rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::NSSize;

    #[test]
    fn a_picture_of_the_window_is_not_the_window() {
        // As measured on macOS 26, on a screen 982 points high.
        let own = NSRect::new(NSPoint::new(100.0, 117.0), NSSize::new(1300.0, 832.0));
        let is_window = |x, y, width, height| {
            let shown = CGRect::new(NSPoint::new(x, y), NSSize::new(width, height));
            is_same(shown, own, 982.0)
        };
        // At rest, while it opens, and at the end of Show Desktop.
        assert!(is_window(100.0, 33.0, 1300.0, 832.0));
        assert!(is_window(99.0, 32.0, 1302.0, 834.0));
        assert!(is_window(99.0, 32.0, 1300.0, 832.0));
        // Mission Control, and App Exposé with one window.
        assert!(!is_window(538.0, 607.0, 437.0, 279.0));
        assert!(!is_window(131.0, 54.0, 1250.0, 800.0));
        // On the way there and back.
        assert!(!is_window(112.0, 49.0, 1276.0, 817.0));
        // Only the size tells, or only the place, as for Show Desktop.
        assert!(!is_window(100.0, 33.0, 1250.0, 800.0));
        assert!(!is_window(16.0, 33.0, 1300.0, 832.0));
        assert!(!is_window(100.0, 60.0, 1300.0, 832.0));
    }
}
