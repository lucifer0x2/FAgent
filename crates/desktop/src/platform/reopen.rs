//! macOS: opening the app while it runs. For an app bundle the system starts no second process,
//! whether by Finder, Spotlight, the Dock or `open`: it asks the one that runs to show itself.
use objc2::{
    ffi,
    runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
    sel, Encode, MainThreadMarker,
};
use objc2_app_kit::NSApplication;
use std::{cell::OnceCell, ffi::CString};

thread_local! {
    /// Set on the main thread, the only one AppKit asks on.
    static REOPENED: OnceCell<Box<dyn Fn()>> = const { OnceCell::new() };
}

/// Calls `reopened` whenever the running app is opened and has no window in sight. A window that
/// is in sight comes to the front by itself. Call it once, with the event loop made: the answer is
/// added to winit's application delegate, which has none.
pub fn on_reopen(reopened: impl Fn() + 'static) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(delegate) = NSApplication::sharedApplication(mtm).delegate() else {
        return;
    };
    if REOPENED.with(|slot| slot.set(Box::new(reopened)).is_ok()) {
        let delegate: &AnyObject = (*delegate).as_ref();
        add_answer(delegate.class());
    }
}

/// `applicationShouldHandleReopen:hasVisibleWindows:`. True leaves the rest to AppKit.
extern "C-unwind" fn answer(_: &AnyObject, _: Sel, _: *mut AnyObject, visible: Bool) -> Bool {
    if visible.is_false() {
        REOPENED.with(|slot| {
            if let Some(reopened) = slot.get() {
                reopened();
            }
        });
    }
    visible
}

fn add_answer(class: &AnyClass) {
    let bool = Bool::ENCODING;
    let types = CString::new(format!("{bool}@:@{bool}")).expect("no NUL in it");
    let method: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject, Bool) -> Bool = answer;
    // SAFETY: `answer` takes the receiver, the selector, the application and a BOOL and returns a
    // BOOL, as NSApplicationDelegate declares it and as `types` says; the runtime copies `types`.
    // Adding does nothing if the class has an answer of its own.
    unsafe {
        let method = std::mem::transmute::<
            extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject, Bool) -> Bool,
            Imp,
        >(method);
        ffi::class_addMethod(
            std::ptr::from_ref(class).cast_mut(),
            sel!(applicationShouldHandleReopen:hasVisibleWindows:),
            method,
            types.as_ptr(),
        );
    }
}
