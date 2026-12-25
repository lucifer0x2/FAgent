//! Whether presses in the tab bar reach the app on macOS, or AppKit keeps them to move the
//! window (`platform::keep_presses`). Sends presses to an invisible window of this process, with
//! and without that call; nothing is sent to the system or to another app.
//!
//! `cargo run -p fagent-desktop --example title_bar_check`
#[cfg(target_os = "macos")]
#[allow(dead_code, unused_imports)]
#[path = "../src/platform/mod.rs"]
mod platform;

#[cfg(target_os = "macos")]
fn main() {
    check::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("only macOS has the tab bar in its title bar");
}

#[cfg(target_os = "macos")]
mod check {
    use super::platform;
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    use objc2_app_kit::{NSView, NSWindow};
    use std::time::{Duration, Instant};
    use winit::{
        application::ApplicationHandler,
        dpi::LogicalSize,
        event::{ElementState, WindowEvent},
        event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
        raw_window_handle::{HasWindowHandle, RawWindowHandle},
        window::{Window, WindowId},
    };

    const BAR: f64 = 58.0;
    /// Points below the window's top edge.
    const PRESSES: [f64; 5] = [6.0, 20.0, 29.0, 40.0, 52.0];

    #[derive(Default)]
    struct Check {
        window: Option<Window>,
        /// The second window is set up as the app's.
        kept: bool,
        sent: bool,
        pointer: f64,
        arrived: Vec<f64>,
        next: Option<Instant>,
    }

    pub fn run() {
        let mut builder = EventLoop::builder();
        platform::start_hidden(&mut builder);
        let mut check = Check::default();
        builder.build().unwrap().run_app(&mut check).unwrap();
        assert_eq!(check.arrived, PRESSES, "AppKit kept a press in the bar");
        println!("pass");
    }

    impl Check {
        fn open(&self, event_loop: &ActiveEventLoop) -> Window {
            let attributes = Window::default_attributes()
                .with_inner_size(LogicalSize::new(1000.0, 600.0))
                .with_active(false)
                .with_visible(false);
            let window = event_loop
                .create_window(platform::own_title_bar(attributes))
                .unwrap();
            if self.kept {
                platform::keep_presses(&window);
            }
            platform::place_buttons(&window, 20.0, BAR);
            let native = native(&window);
            native.setAlphaValue(0.0);
            native.orderBack(None);
            window
        }
    }

    impl ApplicationHandler for Check {
        fn resumed(&mut self, _: &ActiveEventLoop) {}

        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
            match event {
                WindowEvent::CursorMoved { position, .. } => {
                    let scale = self.window.as_ref().unwrap().scale_factor();
                    self.pointer = position.to_logical::<f64>(scale).y;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    ..
                } => self.arrived.push(self.pointer),
                _ => {}
            }
        }

        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            if self.next.is_none_or(|next| next <= Instant::now()) {
                // AppKit lays the title bar out in between.
                self.next = Some(Instant::now() + Duration::from_millis(300));
                match &self.window {
                    None => self.window = Some(self.open(event_loop)),
                    Some(window) if !self.sent => {
                        for y in PRESSES {
                            press(&native(window), y);
                        }
                        self.sent = true;
                    }
                    Some(_) => {
                        let kept = if self.kept { "with" } else { "without" };
                        println!("{kept} keep_presses: {:?} arrived", self.arrived);
                        if self.kept {
                            return event_loop.exit();
                        }
                        *self = Self {
                            kept: true,
                            ..Self::default()
                        };
                    }
                }
            }
            event_loop.set_control_flow(match self.next {
                Some(next) => ControlFlow::WaitUntil(next),
                None => ControlFlow::Poll,
            });
        }
    }

    fn native(window: &Window) -> Retained<NSWindow> {
        let RawWindowHandle::AppKit(handle) = window.window_handle().unwrap().as_raw() else {
            unreachable!()
        };
        // SAFETY: winit's handle is its live `NSView`, used on the main thread only.
        let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
        view.window().unwrap()
    }

    /// Hands the window a press and release, as AppKit does with the user's.
    fn press(window: &NSWindow, y: f64) {
        let mut at = window.frame().origin;
        (at.x, at.y) = (600.0, window.frame().size.height - y);
        for (kind, pressure) in [(1_usize, 1.0_f32), (2, 0.0)] {
            // SAFETY: left mouse down and up with the argument types AppKit declares.
            unsafe {
                let event: Option<Retained<AnyObject>> = msg_send![
                    class!(NSEvent),
                    mouseEventWithType: kind,
                    location: at,
                    modifierFlags: 0_usize,
                    timestamp: 0.0_f64,
                    windowNumber: window.windowNumber(),
                    context: std::ptr::null_mut::<AnyObject>(),
                    eventNumber: 0_isize,
                    clickCount: 1_isize,
                    pressure: pressure
                ];
                let _: () = msg_send![window, sendEvent: &*event.unwrap()];
            }
        }
    }
}
