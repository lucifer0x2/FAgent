//! macOS: whether the window is in front where the pointer is. Mission Control and App Exposé
//! tell nobody that they are open. The system has them in front of every window (the Dock's own
//! windows, which let a question for the window at a point pass), and shows each window as a
//! picture that is smaller than it. So the window is in front where it is the one a press would
//! hit, and while it is shown in its own size.
use super::macos::{ns_view, ns_window};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSEvent, NSWindow};
use objc2_core_foundation::{CFDictionary, CFRetained, CFString, CFType, CGRect, CGSize};
use objc2_core_graphics::{
    kCGWindowBounds, CGRectMakeWithDictionaryRepresentation, CGWindowID,
    CGWindowListCopyWindowInfo, CGWindowListOption,
};
use objc2_foundation::NSPoint;
use winit::{dpi::PhysicalPosition, window::Window};

/// Points by which a window can be shown larger or smaller while it stands in its place: the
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
    front == native.windowNumber() && is_in_its_place(&native)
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

fn is_in_its_place(window: &NSWindow) -> bool {
    // Without an answer the window is taken for what it nearly always is.
    shown(window).is_none_or(|shown| is_same(shown.size, window.frame().size))
}

fn is_same(shown: CGSize, own: CGSize) -> bool {
    let is_near = |a: f64, b: f64| (a - b).abs() <= SLACK;
    is_near(shown.width, own.width) && is_near(shown.height, own.height)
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

    #[test]
    fn a_picture_of_the_window_is_not_the_window() {
        let own = CGSize::new(1300.0, 832.0);
        let is_window = |width, height| is_same(CGSize::new(width, height), own);
        // As measured on macOS 26: at rest, while it opens, and at the end of Show Desktop.
        assert!(is_window(1300.0, 832.0));
        assert!(is_window(1302.0, 834.0));
        assert!(is_window(1300.0, 831.0));
        // Mission Control, and App Exposé with one window.
        assert!(!is_window(437.0, 279.0));
        assert!(!is_window(1250.0, 800.0));
        // On the way there and back.
        assert!(!is_window(1276.0, 817.0));
    }
}
