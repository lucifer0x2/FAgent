//! What the app hears of the pointer. The system can go on telling a window where the pointer is
//! while something else is in front of it: macOS did so with Mission Control open, where the
//! window is a picture among others. The app then hears that the pointer left, and nothing more
//! until its window is in front again. What was pressed in the window is the app's until it is
//! let go of, wherever that happens.
use std::time::{Duration, Instant};
use winit::{
    dpi::PhysicalPosition,
    event::{DeviceId, ElementState, MouseButton, WindowEvent},
};

/// A window that is on its way to its place, when it opens or Mission Control closes, is not in
/// front yet, and the pointer may have come to rest by then. So the app looks again: this often,
/// and for this long after the last move that was kept from it.
const AGAIN: Duration = Duration::from_millis(100);
const ON_ITS_WAY: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
pub struct Pointer {
    /// The app knows of it.
    is_here: bool,
    /// The buttons that were pressed while it was here.
    held: Vec<MouseButton>,
    /// The last move was kept from the app.
    kept: Option<Kept>,
}

#[derive(Debug)]
struct Kept {
    device_id: DeviceId,
    next: Instant,
    until: Instant,
}

impl Pointer {
    /// What the app is to hear instead of `event`, if anything. `is_in_front` answers for a
    /// position in the window.
    pub fn hear(
        &mut self,
        event: WindowEvent,
        now: Instant,
        is_in_front: impl FnOnce(PhysicalPosition<f64>) -> bool,
    ) -> Option<WindowEvent> {
        match event {
            WindowEvent::CursorMoved {
                device_id,
                position,
            } => {
                if self.held.is_empty() && !is_in_front(position) {
                    self.kept = Some(Kept {
                        device_id,
                        next: now + AGAIN,
                        until: now + ON_ITS_WAY,
                    });
                    let was_here = std::mem::take(&mut self.is_here);
                    return was_here.then_some(WindowEvent::CursorLeft { device_id });
                }
                self.is_here = true;
                self.kept = None;
            }
            WindowEvent::CursorLeft { .. } => {
                self.is_here = false;
                self.kept = None;
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.held.retain(|held| *held != button);
                // egui takes no press from a pointer it does not know of.
                if state == ElementState::Pressed && self.is_here {
                    self.held.push(button);
                }
            }
            _ => {}
        }
        Some(event)
    }

    /// The system took over what the hand was doing, and tells nobody how it ends.
    pub fn let_go(&mut self) {
        self.held.clear();
    }

    /// Whether the cursor over the window is none of the app's business.
    pub fn is_away(&self) -> bool {
        !self.is_here && self.held.is_empty()
    }

    /// When to call [`Pointer::look`].
    pub fn due(&self) -> Option<Instant> {
        self.kept.as_ref().map(|kept| kept.next)
    }

    /// A move the app did not hear of, once the window is in front: `find` has the pointer's
    /// position then.
    pub fn look(
        &mut self,
        now: Instant,
        find: impl FnOnce() -> Option<PhysicalPosition<f64>>,
    ) -> Option<WindowEvent> {
        let kept = self.kept.as_mut().filter(|kept| kept.next <= now)?;
        let device_id = kept.device_id;
        if let Some(position) = find() {
            self.kept = None;
            return Some(WindowEvent::CursorMoved {
                device_id,
                position,
            });
        }
        kept.next = now + AGAIN;
        if kept.next > kept.until {
            self.kept = None;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: MouseButton = MouseButton::Left;

    fn device_id() -> DeviceId {
        DeviceId::dummy()
    }

    fn moved(x: f64) -> WindowEvent {
        WindowEvent::CursorMoved {
            device_id: device_id(),
            position: PhysicalPosition::new(x, 0.0),
        }
    }

    fn left() -> WindowEvent {
        WindowEvent::CursorLeft {
            device_id: device_id(),
        }
    }

    fn button(state: ElementState) -> WindowEvent {
        WindowEvent::MouseInput {
            device_id: device_id(),
            state,
            button: LEFT,
        }
    }

    /// A pointer, and whether its window is in front.
    struct Desk {
        pointer: Pointer,
        is_in_front: bool,
        now: Instant,
    }

    impl Desk {
        fn new() -> Self {
            Self {
                pointer: Pointer::default(),
                is_in_front: true,
                now: Instant::now(),
            }
        }

        /// What the app hears, in order.
        fn hears(&mut self, events: impl IntoIterator<Item = WindowEvent>) -> Vec<WindowEvent> {
            let Self {
                pointer,
                is_in_front,
                now,
            } = self;
            let hear = |event| pointer.hear(event, *now, |_| *is_in_front);
            events.into_iter().filter_map(hear).collect()
        }

        fn looks(&mut self, after: Duration, x: f64) -> Option<WindowEvent> {
            self.now += after;
            let found = self.is_in_front.then(|| PhysicalPosition::new(x, 0.0));
            self.pointer.look(self.now, || found)
        }
    }

    #[test]
    fn a_covered_window_hears_once_that_the_pointer_left() {
        let mut desk = Desk::new();
        assert_eq!(
            desk.hears([moved(1.0), moved(2.0)]),
            [moved(1.0), moved(2.0)]
        );
        assert!(!desk.pointer.is_away());
        desk.is_in_front = false;
        assert_eq!(desk.hears([moved(3.0), moved(4.0)]), [left()]);
        assert!(desk.pointer.is_away());
        desk.is_in_front = true;
        assert_eq!(desk.hears([moved(5.0)]), [moved(5.0)], "no click needed");
        assert!(!desk.pointer.is_away());
    }

    #[test]
    fn a_pointer_that_comes_to_a_covered_window_is_not_heard_of() {
        let mut desk = Desk::new();
        assert_eq!(desk.hears([moved(1.0), left()]), [moved(1.0), left()]);
        desk.is_in_front = false;
        assert_eq!(desk.hears([moved(2.0), moved(3.0)]), []);
    }

    #[test]
    fn a_drag_goes_on_over_whatever_covers_the_window() {
        let mut desk = Desk::new();
        let (press, release) = (
            button(ElementState::Pressed),
            button(ElementState::Released),
        );
        desk.hears([moved(1.0), press]);
        desk.is_in_front = false;
        // It also leaves the window.
        let drag = [moved(2.0), left(), moved(-3.0), release];
        assert_eq!(desk.hears(drag.clone()), drag);
        assert_eq!(desk.hears([moved(4.0)]), [left()], "it is over");
    }

    #[test]
    fn a_press_on_what_covers_the_window_is_no_drag() {
        let mut desk = Desk::new();
        desk.is_in_front = false;
        desk.hears([moved(1.0), button(ElementState::Pressed)]);
        assert_eq!(desk.hears([moved(2.0)]), []);
    }

    #[test]
    fn a_window_the_system_moves_is_no_drag_any_more() {
        let mut desk = Desk::new();
        desk.hears([moved(1.0), button(ElementState::Pressed)]);
        desk.pointer.let_go();
        desk.is_in_front = false;
        assert_eq!(desk.hears([moved(2.0)]), [left()]);
    }

    #[test]
    fn a_pointer_at_rest_is_found_when_the_window_has_come_to_its_place() {
        let mut desk = Desk::new();
        assert_eq!(desk.pointer.due(), None);
        desk.is_in_front = false;
        desk.hears([moved(1.0)]);
        assert_eq!(desk.pointer.due(), Some(desk.now + AGAIN));
        assert_eq!(desk.looks(AGAIN / 2, 7.0), None);
        assert_eq!(desk.looks(AGAIN / 2, 7.0), None);
        desk.is_in_front = true;
        assert_eq!(desk.looks(AGAIN / 2, 7.0), None, "not due");
        assert_eq!(desk.looks(AGAIN / 2, 7.0), Some(moved(7.0)));
        assert_eq!(desk.pointer.due(), None);
    }

    #[test]
    fn nobody_looks_for_the_pointer_for_long_or_after_it_left() {
        let mut desk = Desk::new();
        desk.is_in_front = false;
        desk.hears([moved(1.0)]);
        let looks = std::iter::from_fn(|| {
            desk.pointer.due()?;
            desk.looks(AGAIN, 7.0);
            Some(())
        });
        assert_eq!(looks.take(100).count(), 10);
        desk.hears([moved(2.0), left()]);
        assert_eq!(desk.pointer.due(), None);
    }
}
