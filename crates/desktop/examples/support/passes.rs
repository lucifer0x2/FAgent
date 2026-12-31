//! How many render passes this thread has encoded. Neither wgpu nor Vello tells, so this asks Metal's command
//! buffers. On other systems nothing is ever counted.

#[cfg(target_os = "macos")]
pub use mac::{count, watch};

#[cfg(not(target_os = "macos"))]
pub fn watch(_queue: &wgpu::Queue) {}

/// Since the thread began; `None` where they are not counted.
#[cfg(not(target_os = "macos"))]
pub fn count() -> Option<usize> {
    None
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::{
        msg_send,
        rc::Retained,
        runtime::{AnyObject, Imp, Sel},
        sel,
    };
    use std::{cell::Cell, sync::OnceLock};

    static ENCODER: OnceLock<Imp> = OnceLock::new();

    thread_local! {
        static COUNT: Cell<usize> = const { Cell::new(0) };
    }

    type Encoder = extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> *mut AnyObject;

    /// Counts the passes of every queue like this one from now on.
    pub fn watch(queue: &wgpu::Queue) {
        // SAFETY: the queue is only asked for a command buffer, which is dropped unused.
        let Some(queue) = (unsafe { queue.as_hal::<wgpu::hal::api::Metal>() }) else {
            return;
        };
        let raw: *const _ = queue.as_raw();
        // SAFETY: as above; the method takes nothing and returns an object.
        let buffer: Retained<AnyObject> =
            unsafe { msg_send![&*raw.cast::<AnyObject>(), commandBuffer] };
        ENCODER.get_or_init(|| {
            let method = buffer
                .class()
                .instance_method(sel!(renderCommandEncoderWithDescriptor:));
            let method = method.expect("every command buffer has it");
            let original = method.implementation();
            // SAFETY: `next` has the signature of the method, and waits until the original is known.
            unsafe { method.set_implementation(std::mem::transmute::<Encoder, Imp>(next)) };
            original
        });
    }

    extern "C-unwind" fn next(
        buffer: &AnyObject,
        selector: Sel,
        pass: *mut AnyObject,
    ) -> *mut AnyObject {
        COUNT.set(COUNT.get() + 1);
        // SAFETY: the method this one replaced.
        let original: Encoder = unsafe { std::mem::transmute(*ENCODER.wait()) };
        original(buffer, selector, pass)
    }

    /// Since the thread began; `None` where they are not counted.
    pub fn count() -> Option<usize> {
        ENCODER.get().map(|_| COUNT.get())
    }
}
