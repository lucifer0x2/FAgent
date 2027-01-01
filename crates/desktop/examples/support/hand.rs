//! The pointer's events, put into the app's own queue: the pointer of the machine stays where it
//! is, and no other app hears of them. macOS only.
use fagent_desktop::core::Core;
use objc2::{msg_send, rc::Retained, runtime::AnyObject, sel, ClassType, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
use objc2_foundation::NSPoint;
use objc2_quartz_core::CACurrentMediaTime;

pub struct Hand {
    /// The window's number.
    pub window: isize,
}

impl Hand {
    /// An event `x` points from the window's left edge and `y` from its lower one.
    fn event(&self, kind: NSEventType, x: f64, y: f64) -> Retained<NSEvent> {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            NSPoint::new(x, y),
            NSEventModifierFlags::empty(),
            CACurrentMediaTime(),
            self.window,
            None,
            0,
            1,
            1.0,
        )
        .unwrap()
    }

    #[allow(dead_code)]
    pub fn send(&self, kind: NSEventType, x: f64, y: f64) {
        let event = self.event(kind, x, y);
        // SAFETY: AppKit takes events for its queue from every thread.
        unsafe { msg_send![&*app(), postEvent: &*event, atStart: false] }
    }

    /// The same without the queue. While Mission Control shows a picture of the window, AppKit
    /// takes the place of an event in the queue for one on the picture.
    #[allow(dead_code)]
    pub fn send_past_queue(&self, kind: NSEventType, x: f64, y: f64) {
        let event = self.event(kind, x, y);
        // SAFETY: the event is kept until the main thread has passed it to `sendEvent:`.
        unsafe {
            msg_send![
                &*app(),
                performSelectorOnMainThread: sel!(sendEvent:),
                withObject: &*event,
                waitUntilDone: false,
            ]
        }
    }
}

fn app() -> Retained<AnyObject> {
    // SAFETY: every thread may ask for the application, which there is once the window is.
    unsafe { msg_send![NSApplication::class(), sharedApplication] }
}

/// The app's window, once the board of its first tab is there.
pub fn window_number(core: &Core) -> Option<isize> {
    let tab = core.tabs.first()?;
    if tab.board().frames.is_empty() || tab.remaining() > 0 {
        return None;
    }
    let windows = NSApplication::sharedApplication(MainThreadMarker::new()?).windows();
    let window = windows
        .iter()
        .find(|window| window.frame().size.width > 900.0)?;
    Some(window.windowNumber())
}
