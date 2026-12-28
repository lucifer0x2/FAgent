//! When frames came to the screen. wgpu does not tell, so this asks every drawable of the
//! process's Metal layers. Elsewhere than on macOS nothing is ever shown.

/// A frame: when it was shown, in seconds of the system's clock, and the note it was made with.
pub type Shown = (f64, f64);

#[cfg(target_os = "macos")]
pub use mac::{note, take, watch};

#[cfg(not(target_os = "macos"))]
pub fn watch() {}

#[cfg(not(target_os = "macos"))]
pub fn note(_note: f64) {}

#[cfg(not(target_os = "macos"))]
pub fn take() -> Vec<Shown> {
    Vec::new()
}

#[cfg(target_os = "macos")]
mod mac {
    use super::Shown;
    use block2::RcBlock;
    use objc2::{
        msg_send,
        runtime::{AnyObject, Imp, ProtocolObject, Sel},
        sel, ClassType,
    };
    use objc2_metal::MTLDrawable;
    use objc2_quartz_core::CAMetalLayer;
    use std::{
        ptr::NonNull,
        sync::{Mutex, OnceLock},
    };

    static NEXT_DRAWABLE: OnceLock<Imp> = OnceLock::new();
    static NOTE: Mutex<f64> = Mutex::new(0.0);
    static SHOWN: Mutex<Vec<Shown>> = Mutex::new(Vec::new());

    type NextDrawable = extern "C-unwind" fn(&CAMetalLayer, Sel) -> *mut AnyObject;

    /// To be called once, before there is a window.
    pub fn watch() {
        let method = CAMetalLayer::class()
            .instance_method(sel!(nextDrawable))
            .unwrap();
        NEXT_DRAWABLE.set(method.implementation()).unwrap();
        // SAFETY: `next` has the signature of the method, and no layer uses it yet.
        unsafe { method.set_implementation(std::mem::transmute::<NextDrawable, Imp>(next)) };
    }

    extern "C-unwind" fn next(layer: &CAMetalLayer, selector: Sel) -> *mut AnyObject {
        // SAFETY: the method this one replaced.
        let original: NextDrawable = unsafe { std::mem::transmute(*NEXT_DRAWABLE.get().unwrap()) };
        let drawable = original(layer, selector);
        let note = *NOTE.lock().unwrap();
        let handler = RcBlock::new(move |shown: NonNull<ProtocolObject<dyn MTLDrawable>>| {
            // SAFETY: Metal passes the drawable, which lives during the call.
            let at = unsafe { shown.as_ref() }.presentedTime();
            // 0 is a frame that was never shown.
            if at > 0.0 {
                SHOWN.lock().unwrap().push((at, note));
            }
        });
        if !drawable.is_null() {
            // SAFETY: a drawable takes such a block, which it copies.
            let () = unsafe { msg_send![&*drawable, addPresentedHandler: &*handler] };
        }
        drawable
    }

    /// Goes with the frames drawn from now on. A frame gets its drawable when it is complete.
    pub fn note(note: f64) {
        *NOTE.lock().unwrap() = note;
    }

    /// The frames shown since the last call, in order.
    pub fn take() -> Vec<Shown> {
        let mut shown = std::mem::take(&mut *SHOWN.lock().unwrap());
        shown.sort_by(|a, b| a.0.total_cmp(&b.0));
        shown
    }
}
