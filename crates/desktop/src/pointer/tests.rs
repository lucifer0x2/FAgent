use super::*;
use winit::event::MouseScrollDelta;
use ElementState::{Pressed, Released};
use TouchPhase::{Ended, Moved, Started};

/// Between two events of a hand: 120 a second.
const STEP: Duration = Duration::from_micros(8_333);

fn device_id() -> DeviceId {
    DeviceId::dummy()
}

fn moved(x: f64) -> WindowEvent {
    super::moved((device_id(), PhysicalPosition::new(x, 0.0)))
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
        button: MouseButton::Left,
    }
}

fn wheel(phase: TouchPhase) -> WindowEvent {
    WindowEvent::MouseWheel {
        device_id: device_id(),
        delta: MouseScrollDelta::LineDelta(0.0, 1.0),
        phase,
    }
}

fn pinch(phase: TouchPhase) -> WindowEvent {
    WindowEvent::PinchGesture {
        device_id: device_id(),
        delta: 0.01,
        phase,
    }
}

/// A pointer, whether its window is in front, and how often that was asked.
struct Desk {
    pointer: Pointer,
    is_in_front: bool,
    now: Instant,
    asked: usize,
}

impl Desk {
    fn new() -> Self {
        Self {
            pointer: Pointer::default(),
            is_in_front: true,
            now: Instant::now(),
            asked: 0,
        }
    }

    /// What the app hears of events that come at once.
    fn hears(&mut self, events: impl IntoIterator<Item = WindowEvent>) -> Vec<WindowEvent> {
        let mut heard = Vec::new();
        for event in events {
            let answer = self.pointer.hear(event, self.now, |_| {
                self.asked += 1;
                self.is_in_front
            });
            heard.extend(answer.into_iter().flatten());
        }
        heard
    }

    /// Time passes and nothing moves; the system would have the pointer at `x`.
    fn rests(&mut self, time: Duration, x: f64) -> Vec<WindowEvent> {
        let end = self.now + time;
        let mut heard = Vec::new();
        while let Some(due) = self.pointer.due().filter(|due| *due <= end) {
            assert!(self.asked < 1000, "it asks without end");
            self.now = self.now.max(due);
            let asked = std::cell::Cell::new(self.asked);
            let ask = || {
                asked.set(asked.get() + 1);
                self.is_in_front
            };
            let find = || ask().then(|| PhysicalPosition::new(x, 0.0));
            heard.extend(self.pointer.look(self.now, |_| ask(), find));
            self.asked = asked.get();
        }
        self.now = end;
        heard
    }

    /// How often it is asked while `events` come one after another, each `every`.
    fn asks(
        &mut self,
        every: Duration,
        events: impl IntoIterator<Item = [WindowEvent; 2]>,
    ) -> usize {
        let before = self.asked;
        for events in events {
            assert_eq!(self.rests(every, 0.0), []);
            assert_eq!(self.hears(events.clone()), events);
        }
        self.asked - before
    }
}

/// A gesture of 60 steps and its momentum, as winit tells it: each step after its position.
fn gesture(step: fn(TouchPhase) -> WindowEvent) -> Vec<[WindowEvent; 2]> {
    let phases = |steps| {
        let middle = std::iter::repeat_n(Moved, steps);
        std::iter::once(Started).chain(middle).chain([Ended])
    };
    let phases = phases(60).chain(phases(90));
    phases.map(|phase| [moved(5.0), step(phase)]).collect()
}

#[test]
fn a_covered_window_hears_once_that_the_pointer_left() {
    let mut desk = Desk::new();
    assert_eq!(
        desk.hears([moved(1.0), moved(2.0)]),
        [moved(1.0), moved(2.0)]
    );
    assert!(!desk.pointer.is_covered());
    desk.rests(HOLDS, 2.0);
    desk.is_in_front = false;
    desk.rests(HOLDS, 2.0);
    assert_eq!(desk.hears([moved(3.0), moved(4.0)]), [left()]);
    assert!(desk.pointer.is_covered());
    desk.is_in_front = true;
    desk.now += HOLDS;
    assert_eq!(desk.hears([moved(5.0)]), [moved(5.0)], "no click needed");
    assert!(!desk.pointer.is_covered());
}

#[test]
fn a_pointer_that_comes_to_a_covered_window_is_not_heard_of() {
    let mut desk = Desk::new();
    assert_eq!(desk.hears([moved(1.0), left()]), [moved(1.0), left()]);
    assert!(!desk.pointer.is_covered(), "it is elsewhere");
    desk.is_in_front = false;
    // The frame after it sets the plain cursor.
    assert_eq!(desk.hears([moved(2.0), moved(3.0)]), [left()]);
    assert!(desk.pointer.is_covered());
}

#[test]
fn a_hand_that_moves_asks_ten_times_a_second() {
    let mut desk = Desk::new();
    let moves = (0..120).map(|x| [moved(f64::from(x)), moved(f64::from(x) + 0.5)]);
    let asked = desk.asks(STEP, moves);
    assert!((9..=11).contains(&asked), "{asked}");
}

#[test]
fn the_last_move_before_a_cover_is_asked_about_again() {
    let mut desk = Desk::new();
    desk.hears([moved(1.0)]);
    desk.rests(HOLDS / 2, 2.0);
    desk.is_in_front = false;
    assert_eq!(desk.hears([moved(2.0)]), [moved(2.0)], "nobody asks yet");
    assert_eq!(desk.rests(HOLDS / 2, 2.0), [left()]);
}

#[test]
fn a_pointer_at_rest_is_asked_about_once_at_most() {
    let mut desk = Desk::new();
    desk.hears([moved(1.0)]);
    desk.rests(HOLDS * 50, 1.0);
    assert_eq!(desk.asked, 1, "the answer was about the last move");
    desk.hears([moved(2.0), moved(3.0)]);
    desk.rests(HOLDS * 50, 3.0);
    assert_eq!(desk.asked, 3);
}

#[test]
fn a_scroll_or_pinch_asks_at_its_start_and_when_it_is_over() {
    for step in [wheel, pinch] {
        let mut desk = Desk::new();
        assert_eq!(desk.asks(STEP, gesture(step)), 1);
        desk.rests(HOLDS * 50, 5.0);
        assert_eq!(desk.asked, 2);
    }
}

#[test]
fn a_scroll_asks_nothing_when_fingers_rest_or_frames_are_slow() {
    let mut desk = Desk::new();
    let steps = gesture(wheel).into_iter().take(60);
    assert_eq!(desk.asks(HOLDS * 2, steps), 1);
}

#[test]
fn a_mouse_wheel_asks_as_seldom_although_it_tells_no_phases() {
    let mut desk = Desk::new();
    let steps = (0..60).map(|x| [moved(f64::from(x)), wheel(Moved)]);
    assert_eq!(desk.asks(HOLDS / 2, steps), 1);
    desk.rests(HOLDS * 50, 59.0);
    assert_eq!(desk.asked, 2);
}

#[test]
fn a_scroll_whose_end_was_lost_is_over_when_the_pointer_moves() {
    let mut desk = Desk::new();
    desk.hears([moved(1.0), wheel(Started), moved(1.0), wheel(Moved)]);
    desk.rests(HOLDS * 2, 1.0);
    desk.is_in_front = false;
    assert_eq!(desk.hears([moved(2.0)]), [left()]);
}

#[test]
fn a_scroll_that_began_covered_is_asked_about_until_it_is_not() {
    let mut desk = Desk::new();
    desk.is_in_front = false;
    // The step itself is not kept: whom it belongs to is settled in `scroll::Latch`.
    assert_eq!(
        desk.hears([moved(1.0), wheel(Started)]),
        [left(), wheel(Started)]
    );
    desk.is_in_front = true;
    desk.now += HOLDS;
    let step = [moved(1.0), wheel(Moved)];
    assert_eq!(desk.hears(step.clone()), step);
}

#[test]
fn a_drag_goes_on_over_whatever_covers_the_window() {
    let mut desk = Desk::new();
    // Without the press there would be a question about the second move.
    desk.hears([moved(0.0), moved(1.0), button(Pressed)]);
    desk.is_in_front = false;
    assert_eq!(desk.rests(HOLDS * 50, 1.0), []);
    // It also leaves the window.
    let drag = [moved(2.0), left(), moved(-3.0), button(Released)];
    assert_eq!(desk.hears(drag.clone()), drag);
    assert_eq!(desk.asked, 1, "nobody asks during a drag");
}

#[test]
fn a_drag_that_ends_over_what_covers_the_window_leaves_no_pointer() {
    let mut desk = Desk::new();
    desk.hears([moved(1.0), button(Pressed)]);
    desk.is_in_front = false;
    desk.hears([moved(2.0), button(Released)]);
    assert_eq!(desk.rests(Duration::ZERO, 2.0), [left()]);
}

#[test]
fn a_click_is_followed_by_one_question() {
    let mut desk = Desk::new();
    desk.hears([moved(1.0), button(Pressed), moved(1.0), button(Released)]);
    assert_eq!(desk.rests(HOLDS * 50, 1.0), []);
    assert_eq!(desk.asked, 2);
    // Nobody is asked about a pointer that is elsewhere.
    desk.hears([moved(2.0), button(Pressed), left(), button(Released)]);
    assert_eq!(desk.pointer.due(), None);
}

#[test]
fn a_press_is_heard_with_its_position_although_that_was_kept() {
    let mut desk = Desk::new();
    desk.is_in_front = false;
    assert_eq!(desk.hears([moved(1.0)]), [left()]);
    let click = [button(Pressed), button(Released)];
    let [press, release] = click.clone();
    assert_eq!(desk.hears(click), [moved(1.0), press.clone(), release]);
    // It can become a drag.
    desk.hears([moved(1.0), press]);
    assert_eq!(desk.hears([moved(2.0)]), [moved(2.0)]);
}

#[test]
fn a_button_that_comes_up_without_a_word_is_forgotten() {
    // The system moves the window, or the window was hidden.
    let mut desk = Desk::new();
    desk.hears([moved(1.0), button(Pressed)]);
    desk.pointer.let_go();
    desk.is_in_front = false;
    desk.now += HOLDS;
    assert_eq!(desk.hears([moved(2.0)]), [left()]);
}

#[test]
fn a_pointer_at_rest_is_found_when_the_window_has_come_to_its_place() {
    let mut desk = Desk::new();
    desk.is_in_front = false;
    desk.hears([moved(1.0)]);
    assert_eq!(desk.rests(HOLDS * 3, 7.0), []);
    desk.is_in_front = true;
    assert_eq!(desk.rests(HOLDS, 7.0), [moved(7.0)]);
    assert_eq!(desk.pointer.due(), None);
}

#[test]
fn nobody_looks_for_the_pointer_for_long_or_after_it_left() {
    let mut desk = Desk::new();
    desk.is_in_front = false;
    desk.hears([moved(1.0)]);
    desk.rests(ON_ITS_WAY * 50, 7.0);
    assert_eq!(desk.asked, 11, "ten times in the second after the move");
    desk.hears([moved(2.0), left()]);
    assert_eq!(desk.pointer.due(), None);
}
