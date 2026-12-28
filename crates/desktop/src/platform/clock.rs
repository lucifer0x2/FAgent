//! macOS: the refreshes of the screen a window is on.
use super::macos::ns_view;
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol},
    sel, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes};
use objc2_quartz_core::CADisplayLink;
use winit::window::Window;

/// Whether the clock goes on.
type OnBeat = Box<dyn Fn() -> bool>;

define_class!(
    // SAFETY: `NSObject` asks nothing of its subclasses, and this one has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = OnBeat]
    struct Listener;

    impl Listener {
        #[unsafe(method(beat:))]
        fn beat(&self, link: &CADisplayLink) {
            if !(self.ivars())() {
                link.setPaused(true);
            }
        }
    }
);

/// Calls back on the window's thread at every refresh, until it is told to stop or dropped. It
/// follows the window to other screens, and may stand still while the window is not to be seen.
pub struct ScreenClock(Retained<CADisplayLink>);

impl ScreenClock {
    /// `None` before macOS 14.
    pub fn new(window: &Window, on_beat: impl Fn() -> bool + 'static) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let view = ns_view(window)?;
        if !view.respondsToSelector(sel!(displayLinkWithTarget:selector:)) {
            return None;
        }
        let listener = Listener::alloc(mtm).set_ivars(Box::new(on_beat) as OnBeat);
        // SAFETY: `NSObject`'s `init` has this signature. The link keeps the listener, whose
        // `beat:` takes the link, and calls it on the run loop it is added to: this thread's.
        let link = unsafe {
            let listener: Retained<Listener> = msg_send![super(listener), init];
            let link = view.displayLinkWithTarget_selector(&listener, sel!(beat:));
            // Also while a menu is open or the window is being resized.
            link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes);
            link
        };
        Some(Self(link))
    }

    pub fn start(&self) {
        self.0.setPaused(false);
    }
}

impl Drop for ScreenClock {
    fn drop(&mut self) {
        self.0.invalidate();
    }
}
