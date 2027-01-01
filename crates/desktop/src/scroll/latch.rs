//! Whose scroll it is. egui gives all of a frame's scroll to what is under the pointer at the
//! frame's end. What is still owed of a scroll then, the rest of a wheel's step that egui pays
//! out over later frames or the momentum the system carries on with, would move whatever the
//! pointer has come to. So a scroll belongs to the surface it began on and rests while the
//! pointer is elsewhere: egui cannot be told to scroll what is not under the pointer.
use super::{
    by_fingers,
    surface::{surface_at, Surface},
    PAUSE,
};
use egui::{Context, Event, Modifiers, MouseWheelSource, MouseWheelUnit, Pos2, TouchPhase, Vec2};

#[cfg(test)]
mod tests;

/// Seconds without a step after which fingers that are still down begin anew. Their end may have
/// been lost.
const REST: f64 = 1.0;

#[derive(Debug, Default)]
pub struct Latch {
    pointer: Option<Pos2>,
    gesture: Option<Gesture>,
    /// Where the mouse wheel's last step went. egui may still owe a part of it.
    wheel: Option<Surface>,
}

/// What fingers do between a start and an end, and the momentum after it.
#[derive(Debug)]
struct Gesture {
    /// Of one that began before the app knew of the pointer, the first surface it meets.
    on: Option<Surface>,
    /// The position that came with its last step.
    at: Option<Pos2>,
    /// Between a start and an end; some devices tell neither.
    touching: bool,
    /// The time of its last event.
    last: f64,
    /// The length of its last step over `on`, or of the shortest one since.
    slowest: f32,
}

impl Gesture {
    /// Whether a step of fingers is a new gesture although no start said so.
    fn is_over(&self, now: f64, length: f32) -> bool {
        if self.touching {
            return now - self.last > REST;
        }
        // A device that tells no phases, or a program that smooths a wheel. What it still owes
        // only gets slower: a step far longer than those before is a new push.
        now - self.last > PAUSE || length > 2.0 * self.slowest + 4.0
    }
}

impl Latch {
    /// Takes the scroll out of one frame's events that belongs to another surface than the one
    /// the pointer is on when the frame ends, and the positions of steps that are not the
    /// pointer's. To be called before [`super::Trackpad::arrange`].
    pub fn hold(&mut self, context: &Context, events: &mut Vec<Event>, now: f64) {
        let mut out = Vec::with_capacity(events.len() + 1);
        let mut steps = Vec::new();
        // The pointer before its last move.
        let mut before = self.pointer;
        for event in events.drain(..) {
            match event {
                Event::PointerMoved(at) => before = self.pointer.replace(at),
                Event::PointerButton { pos, .. } => self.pointer = Some(pos),
                Event::PointerGone => self.pointer = None,
                Event::MouseWheel {
                    unit,
                    delta,
                    phase,
                    source,
                    ..
                } => {
                    let fingers = by_fingers(unit, source);
                    let on = if fingers {
                        // winit tells of a step's position right before the step.
                        let at = match out.last() {
                            Some(Event::PointerMoved(at)) => Some(*at),
                            _ => None,
                        };
                        let starts = phase == TouchPhase::Start && delta != Vec2::ZERO;
                        if at.is_some() && !self.is_news(at, starts && before.is_none()) {
                            out.pop();
                            self.pointer = before;
                        }
                        self.step(context, at, (delta, phase, source), now)
                    } else {
                        surface_at(context, self.pointer)
                    };
                    steps.push((out.len(), on, fingers));
                }
                _ => {}
            }
            out.push(event);
        }
        let over = surface_at(context, self.pointer);
        let left = self.wheel.take_if(|on| *on != over).is_some();
        for (index, on, fingers) in steps {
            if on == over {
                if !fingers {
                    self.wheel = Some(on);
                }
            } else if let Event::MouseWheel { delta, .. } = &mut out[index] {
                // Its phase still counts.
                *delta = Vec2::ZERO;
            }
        }
        if left {
            // An end makes egui forget what it owes.
            let end = Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: Vec2::ZERO,
                phase: TouchPhase::End,
                source: MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            };
            out.insert(0, end);
        }
        *events = out;
    }

    /// Whether the position of a step tells where the pointer is. macOS may give all steps of a
    /// gesture and its momentum the one it began at, wherever the mouse has gone since; the mouse
    /// tells of its moves itself. `lost`: a gesture begins, and it is not known where the pointer
    /// is.
    fn is_news(&self, at: Option<Pos2>, lost: bool) -> bool {
        let told = self.gesture.as_ref().and_then(|gesture| gesture.at);
        lost || at != told
    }

    /// Follows the gesture. Returns the surface it belongs to.
    fn step(
        &mut self,
        context: &Context,
        at: Option<Pos2>,
        (delta, phase, source): (Vec2, TouchPhase, MouseWheelSource),
        now: f64,
    ) -> Surface {
        let here = self.pointer.map(|at| surface_at(context, Some(at)));
        let length = delta.length();
        let momentum = source == MouseWheelSource::Momentum;
        let starts = phase == TouchPhase::Start && !momentum;
        let kept = self
            .gesture
            .take()
            .filter(|gesture| momentum || !starts && !gesture.is_over(now, length));
        let mut gesture = kept.unwrap_or(Gesture {
            on: here,
            at,
            touching: false,
            last: now,
            slowest: f32::INFINITY,
        });
        gesture.on = gesture.on.or(here);
        gesture.at = at.or(gesture.at);
        gesture.last = now;
        gesture.touching |= starts;
        gesture.touching &= !matches!(phase, TouchPhase::End | TouchPhase::Cancel);
        if length > 0.0 {
            let before = if gesture.on == here {
                f32::INFINITY
            } else {
                gesture.slowest
            };
            gesture.slowest = length.min(before);
        }
        let on = self.gesture.insert(gesture).on;
        on.unwrap_or_else(|| surface_at(context, None))
    }
}
