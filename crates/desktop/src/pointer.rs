//! What the app hears of the pointer. The system can go on telling a window where the pointer is
//! while something else is in front of it: macOS did so with Mission Control open, where the
//! window is a picture among others. The app then hears that the pointer left, and nothing more
//! until its window is in front again. What was pressed in the window is the app's until it is
//! let go of, wherever that happens.
//!
//! Whether the window is in front is a question to another process, and the thread that draws
//! waits for the answer. So it is asked seldom: an answer holds for a while, and for all of a
//! scroll or pinch.
use std::time::{Duration, Instant};
use winit::{
    dpi::PhysicalPosition,
    event::{DeviceId, ElementState, MouseButton, TouchPhase, WindowEvent},
};

#[cfg(test)]
mod tests;

/// How long an answer holds. The hover of a covered window is gone after this at the latest;
/// Mission Control takes almost three times as long to open.
const HOLDS: Duration = Duration::from_millis(100);
/// A window that is on its way to its place, when it opens or Mission Control closes, is not in
/// front yet, and the pointer may have come to rest by then. So the app asks on for this long
/// after the last move that was kept from it.
const ON_ITS_WAY: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
pub struct Pointer {
    /// Where the system had it last, since it came to the window.
    at: Option<(DeviceId, PhysicalPosition<f64>)>,
    /// The app knows of it.
    is_here: bool,
    /// The buttons that were pressed in the window.
    held: Vec<MouseButton>,
    /// Between the start and the end of a scroll or pinch, or of its momentum. A mouse wheel
    /// tells neither.
    is_scrolling: bool,
    answer: Option<Answer>,
    /// When a move was last kept from the app.
    kept: Option<Instant>,
}

/// Whether the window is in front at the pointer.
#[derive(Debug)]
struct Answer {
    is_in_front: bool,
    /// How long it holds.
    until: Instant,
    /// To be asked again then, although nothing moves.
    again: bool,
}

/// What the app hears for one event, in order.
pub type Heard = [Option<WindowEvent>; 2];

impl Pointer {
    /// What the app is to hear instead of `event`. `is_in_front` answers for a position in the
    /// window.
    pub fn hear(
        &mut self,
        event: WindowEvent,
        now: Instant,
        is_in_front: impl FnOnce(PhysicalPosition<f64>) -> bool,
    ) -> Heard {
        let mut before = None;
        match &event {
            WindowEvent::CursorMoved {
                device_id,
                position,
            } => {
                let was_covered = self.is_covered();
                let is_still = self.at.is_some_and(|(_, at)| at == *position);
                self.at = Some((*device_id, *position));
                if self.held.is_empty() && !self.finds_window(now, is_still, is_in_front) {
                    // Also for a pointer it did not know of: the cursor is no longer its own.
                    return [self.leave(now).filter(|_| !was_covered), None];
                }
                self.is_here = true;
            }
            WindowEvent::CursorLeft { .. } => {
                *self = Self {
                    held: std::mem::take(&mut self.held),
                    ..Self::default()
                };
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let was_held = !self.held.is_empty();
                self.held.retain(|held| held != button);
                if *state == ElementState::Pressed {
                    // The system gives a press to the window it hit. egui takes none from a
                    // pointer it does not know of.
                    if let (false, Some(at)) = (self.is_here, self.at) {
                        before = Some(moved(at));
                        self.is_here = true;
                    }
                    if self.is_here {
                        self.held.push(*button);
                    }
                } else if was_held && self.held.is_empty() {
                    // Nobody asked during the drag.
                    self.answer = self.at.map(|_| Answer {
                        is_in_front: true,
                        until: now,
                        again: true,
                    });
                }
            }
            WindowEvent::MouseWheel { phase, .. }
            | WindowEvent::PinchGesture { phase, .. }
            | WindowEvent::RotationGesture { phase, .. } => self.step(*phase, now),
            _ => {}
        }
        [before, Some(event)]
    }

    /// The system took over what the hand was doing, and tells nobody how it ends.
    pub fn let_go(&mut self) {
        self.held.clear();
    }

    /// The system has the pointer over the window and the app does not: something covers it.
    pub fn is_covered(&self) -> bool {
        !self.is_here && self.answer.as_ref().is_some_and(|last| !last.is_in_front)
    }

    /// When to call [`Pointer::look`].
    pub fn due(&self) -> Option<Instant> {
        let last = self.answer.as_ref().filter(|last| last.again)?;
        let waits = self.is_scrolling && last.is_in_front || !self.held.is_empty();
        (!waits).then_some(last.until)
    }

    /// Asks without a move: `is_in_front` about the last one, or, when the app does not know of
    /// the pointer, `find`, which has its position once the window is in front.
    pub fn look(
        &mut self,
        now: Instant,
        is_in_front: impl FnOnce(PhysicalPosition<f64>) -> bool,
        find: impl FnOnce() -> Option<PhysicalPosition<f64>>,
    ) -> Option<WindowEvent> {
        self.due().filter(|due| *due <= now)?;
        let (device_id, at) = self.at?;
        if self.is_here {
            let is_in_front = self.keep(now, is_in_front(at), false);
            return if is_in_front { None } else { self.leave(now) };
        }
        let Some(at) = find() else {
            let end = self.kept.map(|kept| kept + ON_ITS_WAY);
            self.keep(now, false, end.is_some_and(|end| now + HOLDS <= end));
            return None;
        };
        self.keep(now, true, false);
        self.is_here = true;
        self.at = Some((device_id, at));
        self.at.map(moved)
    }

    /// The answer for a move, asked for if the last one does not hold.
    fn finds_window(
        &mut self,
        now: Instant,
        is_still: bool,
        is_in_front: impl FnOnce(PhysicalPosition<f64>) -> bool,
    ) -> bool {
        if let Some(last) = &mut self.answer {
            // Fingers that scroll rest on the pointer: when it moves, their end was lost.
            let scrolls = last.is_in_front && self.is_scrolling && is_still;
            if scrolls || now < last.until {
                last.again = true;
                return last.is_in_front;
            }
        }
        let is_in_front = self.at.is_none_or(|(_, at)| is_in_front(at));
        self.keep(now, is_in_front, false)
    }

    fn keep(&mut self, now: Instant, is_in_front: bool, again: bool) -> bool {
        self.answer = Some(Answer {
            is_in_front,
            until: now + HOLDS,
            again,
        });
        is_in_front
    }

    /// The window is covered: what the app hears of it.
    fn leave(&mut self, now: Instant) -> Option<WindowEvent> {
        self.kept = Some(now);
        self.is_here = false;
        if let Some(last) = &mut self.answer {
            last.again = true;
        }
        let (device_id, _) = self.at?;
        Some(WindowEvent::CursorLeft { device_id })
    }

    /// A step of a scroll or pinch. winit tells its position before it.
    fn step(&mut self, phase: TouchPhase, now: Instant) {
        self.is_scrolling = match phase {
            TouchPhase::Started => true,
            TouchPhase::Moved => self.is_scrolling,
            TouchPhase::Ended | TouchPhase::Cancelled => false,
        };
        if let Some(last) = self.answer.as_mut().filter(|last| last.is_in_front) {
            // The next step asks nothing.
            last.until = now + HOLDS;
        }
    }
}

fn moved((device_id, position): (DeviceId, PhysicalPosition<f64>)) -> WindowEvent {
    WindowEvent::CursorMoved {
        device_id,
        position,
    }
}
