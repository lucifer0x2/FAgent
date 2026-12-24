//! Trackpad scrolling as the fingers make it. egui 0.37 drops the first step of a gesture and the
//! steps that share a frame with its end, and once the fingers have rested for a second it pays
//! further steps out over later frames. This puts the events in an order egui applies whole and
//! at once. Mouse wheels keep egui's smoothing: their steps are large.
use egui::{Event, Modifiers, MouseWheelSource, MouseWheelUnit, TouchPhase, Vec2};

/// Seconds without a step after which egui may have ended the gesture by itself: it waits a
/// second for fingers and 150 ms for momentum.
const PAUSE: f64 = 0.1;

#[derive(Debug, Default)]
pub struct Trackpad {
    /// Between a start and an end; some devices tell neither.
    touching: bool,
    /// Kept through a gesture, as in egui: letting go of Cmd does not turn a zoom into a scroll.
    modifiers: Modifiers,
    /// The time of the gesture's last step.
    last: Option<f64>,
    /// The end of a gesture that moved in the last frame.
    end: Option<Event>,
}

impl Trackpad {
    /// Rewrites one frame's events. An end that waits comes with the next frame, which egui asks
    /// for after every event.
    pub fn arrange(&mut self, events: &mut Vec<Event>, now: f64) {
        let mut moved = false;
        let mut out: Vec<Event> = self.end.take().into_iter().collect();
        for event in events.drain(..) {
            let Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta,
                phase,
                source: source @ (MouseWheelSource::Trackpad | MouseWheelSource::Momentum),
                modifiers,
            } = event
            else {
                out.push(event);
                continue;
            };
            let paused = self.last.is_none_or(|last| now - last > PAUSE);
            if phase == TouchPhase::Start {
                self.touching = true;
                self.modifiers = modifiers;
            } else if !self.touching && paused {
                self.modifiers = modifiers;
            } else {
                self.modifiers |= modifiers;
            }
            let latched = self.modifiers;
            let mut step = |phase, delta| {
                out.push(Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta,
                    phase,
                    source,
                    modifiers: latched,
                });
            };
            let moves = delta != Vec2::ZERO;
            if phase == TouchPhase::Start || moves && paused {
                step(TouchPhase::Start, Vec2::ZERO);
                // It would undo the steps of this frame; the new start ends the old gesture too.
                self.end = None;
            }
            if moves {
                step(TouchPhase::Move, delta);
                self.last = Some(now);
                moved = true;
            }
            if matches!(phase, TouchPhase::End | TouchPhase::Cancel) {
                step(phase, Vec2::ZERO);
                (self.touching, self.last) = (false, None);
                if moved {
                    self.end = out.pop();
                }
            }
        }
        *events = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Context, RawInput, Rect, ScrollArea};
    use MouseWheelSource::{Momentum, Trackpad as Fingers};
    use TouchPhase::{End, Move, Start};

    /// A list of 5000 pt in a window of 400, and what the app does around it.
    struct List {
        context: Context,
        trackpad: Option<Trackpad>,
        time: f64,
        /// How far the painted content is scrolled.
        painted: f32,
        zoom: f32,
    }

    impl List {
        fn new(arranged: bool) -> Self {
            let context = Context::default();
            crate::ui::install(&context);
            let mut list = Self {
                context,
                trackpad: arranged.then(Trackpad::default),
                time: 0.0,
                painted: 0.0,
                zoom: 1.0,
            };
            list.frame(&[]);
            list.frame(&[]);
            list
        }

        fn frame(&mut self, steps: &[(TouchPhase, MouseWheelSource, f32)]) {
            self.frame_with(steps, Modifiers::NONE);
        }

        fn frame_with(
            &mut self,
            steps: &[(TouchPhase, MouseWheelSource, f32)],
            modifiers: Modifiers,
        ) {
            self.time += 1.0 / 60.0;
            let mut events = vec![Event::PointerMoved(pos2(200.0, 200.0))];
            events.extend(steps.iter().map(|&(phase, source, y)| Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, -y),
                phase,
                source,
                modifiers,
            }));
            if let Some(trackpad) = &mut self.trackpad {
                trackpad.arrange(&mut events, self.time);
            }
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 400.0))),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let (painted, zoom) = (&mut self.painted, &mut self.zoom);
            let mut output = self.context.run_ui(input, |ui| {
                *zoom *= ui.input(|input| input.zoom_delta());
                crate::ui::settled(ui, |ui| {
                    ScrollArea::vertical()
                        .auto_shrink(false)
                        .show_viewport(ui, |ui, view| {
                            ui.set_height(5000.0);
                            *painted = view.top();
                        });
                });
            });
            // Nothing is painted here.
            output.textures_delta.clear();
        }

        fn rest(&mut self, seconds: f64) {
            self.time += seconds;
            self.frame(&[]);
        }
    }

    /// A flick: the fingers let go in the frame of their last step, and the system carries on.
    const FLICK: [&[(TouchPhase, MouseWheelSource, f32)]; 6] = [
        &[(Start, Fingers, 4.0), (Move, Fingers, 12.0)],
        &[(Move, Fingers, 30.0), (Move, Fingers, 34.0)],
        &[(Move, Fingers, 36.0), (End, Fingers, 0.0)],
        &[(Start, Momentum, 34.0), (Move, Momentum, 30.0)],
        &[(Move, Momentum, 12.0), (Move, Momentum, 3.0)],
        &[(End, Momentum, 0.0)],
    ];

    #[test]
    fn a_flick_moves_the_list_as_far_as_the_fingers_in_every_frame() {
        let mut list = List::new(true);
        let mut fingers = 0.0;
        for steps in FLICK {
            list.frame(steps);
            fingers += steps.iter().map(|step| step.2).sum::<f32>();
            assert_eq!(list.painted, fingers);
        }
        list.rest(0.5);
        assert_eq!(list.painted, fingers, "nothing is paid out later");
    }

    #[test]
    fn egui_alone_loses_part_of_a_flick() {
        // Once this fails, egui may not need this module any more.
        let mut list = List::new(false);
        for steps in FLICK {
            list.frame(steps);
        }
        assert!(list.painted < 130.0, "{} of 195", list.painted);
    }

    #[test]
    fn the_list_turns_at_its_end_at_once_after_a_long_pull_and_a_rest() {
        let mut list = List::new(true);
        list.frame(&[(Start, Fingers, 0.0), (Move, Fingers, 6000.0)]);
        assert_eq!(list.painted, 4600.0);
        for _ in 0..4 {
            list.frame(&[(Move, Fingers, 60.0)]);
        }
        list.rest(1.2);
        for _ in 0..4 {
            list.frame(&[(Move, Fingers, 60.0)]);
        }
        for step in 1..=5_u8 {
            list.frame(&[(Move, Fingers, -20.0)]);
            assert_eq!(list.painted, 4600.0 - 20.0 * f32::from(step));
        }
    }

    #[test]
    fn a_device_without_phases_scrolls_whole_and_does_not_keep_the_command_key() {
        let mut list = List::new(true);
        list.frame_with(&[(Move, Fingers, 40.0)], Modifiers::COMMAND);
        let zoom = list.zoom;
        assert_ne!(zoom, 1.0);
        assert_eq!(list.painted, 0.0);
        list.rest(0.3);
        for step in 1..=3_u8 {
            list.frame(&[(Move, Fingers, 40.0)]);
            assert_eq!(list.painted, 40.0 * f32::from(step));
        }
        assert_eq!(list.zoom, zoom);
    }

    #[test]
    fn letting_go_of_the_command_key_does_not_turn_a_zoom_into_a_scroll() {
        let mut list = List::new(true);
        list.frame_with(&[(Start, Fingers, 5.0)], Modifiers::COMMAND);
        list.frame(&[(Move, Fingers, 20.0)]);
        list.rest(0.5);
        list.frame(&[(Move, Fingers, 20.0), (End, Fingers, 0.0)]);
        assert_eq!(list.painted, 0.0);
        list.frame(&[(Start, Fingers, 7.0)]);
        assert_eq!(list.painted, 7.0, "the next gesture scrolls");
    }
}
