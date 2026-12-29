//! Scrolling as the fingers make it. egui 0.37 drops the first step of a trackpad gesture and the
//! steps that share a frame with its end, and once the fingers have rested for a second it pays
//! further steps out over later frames. It also keeps the keys of a whole gesture, so letting go
//! of Shift would not turn it, and zooms by all of a frame's steps when Cmd is down at its end.
//! This puts the events in an order egui applies whole and at once, and makes the zoom itself.
//! Mouse wheels keep egui's smoothing: their steps are large. Before that, `latch` takes out what
//! belongs to another surface than the one under the pointer.
use egui::{Event, InputOptions, Modifiers, MouseWheelSource, MouseWheelUnit, TouchPhase, Vec2};

mod latch;
mod surface;

pub use latch::Latch;
pub use surface::mark;

/// Seconds without a step after which egui may have ended the gesture by itself: it waits a
/// second for fingers and 150 ms for momentum.
const PAUSE: f64 = 0.1;

#[derive(Debug, Default)]
pub struct Trackpad {
    /// Between a start and an end; some devices tell neither.
    touching: bool,
    /// The keys the gesture goes by (see [`during`]).
    modifiers: Modifiers,
    /// The time of the gesture's last step.
    last: Option<f64>,
    /// The end of a gesture that moved in the last frame.
    end: Option<Event>,
    /// The keys of the mouse wheel's last step.
    wheel: Modifiers,
}

/// Whether a step comes from a trackpad, or from a program that acts like one, and not from a
/// wheel.
fn by_fingers(unit: MouseWheelUnit, source: MouseWheelSource) -> bool {
    unit == MouseWheelUnit::Point
        && matches!(
            source,
            MouseWheelSource::Trackpad | MouseWheelSource::Momentum
        )
}

/// The keys of a gesture that began with `held`, once the keys are `now`. Shift and Alt turn it
/// at once. Letting go of Cmd does not turn a zoom into a scroll, as in egui.
fn during(held: Modifiers, now: Modifiers) -> Modifiers {
    Modifiers {
        shift: now.shift,
        alt: now.alt,
        ..held | now
    }
}

/// What a step zooms by with these keys, as egui has it; `None` when it scrolls.
fn zoom(keys: Modifiers, step: Vec2) -> Option<Event> {
    let egui = InputOptions::default();
    let factor = (egui.scroll_zoom_speed * (step.x + step.y)).exp();
    keys.matches_any(egui.zoom_modifier)
        .then_some(Event::Zoom(factor))
}

impl Trackpad {
    /// Rewrites one frame's events. An end that waits comes with the next frame, which egui asks
    /// for after every event.
    pub fn arrange(&mut self, events: &mut Vec<Event>, now: f64) {
        let mut moved = false;
        let mut out: Vec<Event> = self.end.take().into_iter().collect();
        for event in events.drain(..) {
            let Event::MouseWheel {
                unit,
                delta,
                phase,
                source,
                modifiers,
            } = event
            else {
                out.push(event);
                continue;
            };
            let momentum = source == MouseWheelSource::Momentum;
            if !by_fingers(unit, source) {
                self.turn_wheel(unit, source, modifiers, &mut out);
                out.push(event);
                continue;
            }
            let moves = delta != Vec2::ZERO;
            let paused = self.last.is_none_or(|last| now - last > PAUSE);
            let held = self.modifiers;
            if momentum {
                // The system carries on what the fingers did, whatever the keys are now.
            } else if phase == TouchPhase::Start || !self.touching && paused {
                self.modifiers = modifiers;
            } else if moves {
                self.modifiers = during(held, modifiers);
            }
            self.touching |= phase == TouchPhase::Start;
            let modifiers = self.modifiers;
            let zoom = zoom(modifiers, delta);
            let step = |phase, delta| Event::MouseWheel {
                unit,
                delta,
                phase,
                source,
                modifiers,
            };
            if let Some(zoom) = zoom {
                // egui would zoom by the frame's scrolling too. It never hears of these steps.
                out.extend(moves.then_some(zoom));
            } else {
                // Only a start makes egui forget keys.
                if phase == TouchPhase::Start || moves && (paused || modifiers != held) {
                    out.push(step(TouchPhase::Start, Vec2::ZERO));
                    // It would undo the steps of this frame; the new start ends the old gesture
                    // too.
                    self.end = None;
                }
                if moves {
                    out.push(step(TouchPhase::Move, delta));
                    moved = true;
                }
            }
            if moves {
                self.last = Some(now);
            }
            if matches!(phase, TouchPhase::End | TouchPhase::Cancel) {
                out.push(step(phase, Vec2::ZERO));
                (self.touching, self.last) = (false, None);
                if moved {
                    self.end = out.pop();
                }
            }
        }
        *events = out;
    }

    /// Before a wheel's step with other keys: drops what egui still pays out of the steps
    /// before, which would go on sideways, or scroll what was a zoom.
    fn turn_wheel(
        &mut self,
        unit: MouseWheelUnit,
        source: MouseWheelSource,
        modifiers: Modifiers,
        out: &mut Vec<Event>,
    ) {
        if unit == MouseWheelUnit::Point || modifiers == self.wheel {
            return;
        }
        self.wheel = modifiers;
        out.push(Event::MouseWheel {
            unit,
            delta: Vec2::ZERO,
            phase: TouchPhase::End,
            source,
            modifiers,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Context, RawInput, Rect, ScrollArea};
    use MouseWheelSource::Wheel;
    use MouseWheelSource::{Momentum, Trackpad as Fingers};
    use TouchPhase::{End, Move, Start};

    const SHIFT: Modifiers = Modifiers::SHIFT;

    /// A list of 5000 pt in a window of 400, and what the app does around it.
    struct List {
        context: Context,
        trackpad: Option<Trackpad>,
        time: f64,
        /// How far the painted content is scrolled.
        painted: f32,
        /// What the last frame would pan a board by.
        pan: Vec2,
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
                pan: Vec2::ZERO,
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
            let events = steps.iter().map(|&(phase, source, y)| Event::MouseWheel {
                unit: match source {
                    Wheel => MouseWheelUnit::Line,
                    _ => MouseWheelUnit::Point,
                },
                delta: vec2(0.0, -y),
                phase,
                source,
                modifiers,
            });
            self.frame_of(events.collect());
        }

        fn frame_of(&mut self, wheel: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let mut events = vec![Event::PointerMoved(pos2(200.0, 200.0))];
            events.extend(wheel);
            if let Some(trackpad) = &mut self.trackpad {
                trackpad.arrange(&mut events, self.time);
            }
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 400.0))),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let (painted, pan, zoom) = (&mut self.painted, &mut self.pan, &mut self.zoom);
            let mut first = true;
            let mut output = self.context.run_ui(input, |ui| {
                if std::mem::take(&mut first) {
                    *pan = ui.input(|input| input.smooth_scroll_delta());
                }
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

    fn step(phase: TouchPhase, y: f32, modifiers: Modifiers) -> Event {
        Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, y),
            phase,
            source: Fingers,
            modifiers,
        }
    }

    #[test]
    fn the_command_key_zooms_only_with_the_steps_after_it() {
        const CMD: Modifiers = Modifiers::COMMAND;
        let zoomed = |y: f32| (y / 200.0).exp();
        let near = |a: f32, b: f32| (a - b).abs() < 1e-6;
        // Pressed while the fingers move, all in one frame.
        let mut list = List::new(true);
        list.frame_of(vec![
            step(Start, 0.0, Modifiers::NONE),
            step(Move, -20.0, Modifiers::NONE),
            step(Move, -2.0, CMD),
        ]);
        assert_eq!(list.pan, vec2(0.0, -20.0));
        assert!(near(list.zoom, zoomed(-2.0)), "{}", list.zoom);
        assert_eq!(list.painted, 20.0);
        // One gesture ends as a zoom and the next one pans, in one frame again.
        list.zoom = 1.0;
        list.frame_of(vec![
            step(Move, -3.0, CMD),
            step(End, 0.0, CMD),
            step(Start, -7.0, Modifiers::NONE),
        ]);
        assert_eq!(list.pan, vec2(0.0, -7.0));
        assert!(near(list.zoom, zoomed(-3.0)), "{}", list.zoom);
        // The other way round, with an end that has to wait for the next frame.
        list.zoom = 1.0;
        list.frame_of(vec![
            step(Move, -5.0, Modifiers::NONE),
            step(End, 0.0, Modifiers::NONE),
            step(Start, -4.0, CMD),
        ]);
        assert_eq!(list.pan, vec2(0.0, -5.0));
        assert!(near(list.zoom, zoomed(-4.0)), "{}", list.zoom);
        list.frame_of(vec![step(Move, -6.0, Modifiers::NONE)]);
        assert_eq!(list.pan, Vec2::ZERO, "it goes on as a zoom");
        assert!(near(list.zoom, zoomed(-10.0)), "{}", list.zoom);
        list.rest(0.5);
        assert_eq!(list.painted, 32.0, "nothing is paid out later");
        assert!(near(list.zoom, zoomed(-10.0)));
    }

    #[test]
    fn a_zoom_is_as_large_as_egui_makes_it() {
        let zoom = |arranged| {
            let mut list = List::new(arranged);
            list.frame_of(vec![step(Start, 0.0, Modifiers::COMMAND)]);
            list.frame_of(vec![step(Move, -31.0, Modifiers::COMMAND | SHIFT)]);
            list.zoom
        };
        assert!((zoom(true) - zoom(false)).abs() < 1e-6);
        assert!(zoom(true) < 0.9);
    }

    #[test]
    fn a_gesture_turns_with_the_shift_key_at_its_next_step() {
        let mut list = List::new(true);
        list.frame_with(&[(Start, Fingers, 0.0), (Move, Fingers, 10.0)], SHIFT);
        assert_eq!(list.pan, vec2(-10.0, 0.0));
        list.frame(&[(Move, Fingers, 11.0)]);
        assert_eq!(list.pan, vec2(0.0, -11.0), "let go");
        list.frame_with(&[(Move, Fingers, 12.0)], SHIFT);
        assert_eq!(list.pan, vec2(-12.0, 0.0), "pressed again");
        list.frame_of(vec![
            step(Move, -13.0, SHIFT),
            step(Move, -14.0, Modifiers::NONE),
        ]);
        assert_eq!(list.pan, vec2(-13.0, -14.0), "both in one frame");
    }

    #[test]
    fn momentum_goes_on_the_way_the_fingers_left() {
        const SHIFTED: Vec2 = vec2(-1.0, 0.0);
        const STRAIGHT: Vec2 = vec2(0.0, -1.0);
        // Shift is let go with the fingers, before the system carries on, and pressed later.
        for (fingers, later, way) in [
            (SHIFT, Modifiers::NONE, SHIFTED),
            (Modifiers::NONE, SHIFT, STRAIGHT),
        ] {
            let mut list = List::new(true);
            list.frame_with(&[(Start, Fingers, 0.0), (Move, Fingers, 30.0)], fingers);
            list.frame_with(&[(End, Fingers, 0.0)], later);
            for speed in [28.0, 20.0, 9.0] {
                let phase = if speed == 28.0 { Start } else { Move };
                list.frame_with(&[(phase, Momentum, speed)], later);
                assert_eq!(list.pan, way * speed);
            }
            list.frame_with(&[(End, Momentum, 0.0)], later);
            list.frame_with(&[(Start, Fingers, 5.0)], later);
            let next = if later.shift { SHIFTED } else { STRAIGHT };
            assert_eq!(list.pan, next * 5.0, "the next gesture goes by the key");
        }
    }

    #[test]
    fn momentum_after_a_zoom_does_not_scroll() {
        let mut list = List::new(true);
        list.frame_with(&[(Start, Fingers, 5.0)], Modifiers::COMMAND);
        list.frame(&[(Move, Fingers, 20.0), (End, Fingers, 0.0)]);
        list.frame(&[(Start, Momentum, 18.0)]);
        list.frame(&[(Move, Momentum, 9.0), (End, Momentum, 0.0)]);
        assert_eq!(list.painted, 0.0);
    }

    #[test]
    fn a_mouse_wheel_turns_with_the_shift_key_and_leaves_nothing_behind() {
        let mut list = List::new(true);
        list.frame_with(&[(Move, Wheel, 3.0)], SHIFT);
        assert!(list.pan.x < 0.0 && list.pan.y == 0.0);
        list.frame_with(&[], SHIFT);
        assert!(list.pan.x < 0.0, "egui still pays the first step out");
        list.frame(&[(Move, Wheel, 3.0)]);
        let mut down = list.pan;
        for _ in 0..60 {
            assert_eq!(list.pan.x, 0.0);
            list.frame(&[]);
            down += list.pan;
        }
        assert!(down.y < -50.0, "{down}");
        // With the same keys the steps still add up.
        list.frame(&[(Move, Wheel, 3.0)]);
        let one = list.pan.y;
        list.frame(&[(Move, Wheel, 3.0)]);
        assert!(list.pan.y < one * 1.5, "{} after {one}", list.pan.y);
    }
}
