//! When the window is drawn: once per refresh of its screen, when the refresh begins.
//!
//! Drawing as soon as something changed is not faster. Frames then wait in the surface's queue
//! behind each other, each with the input of the moment it was begun: what is dragged follows the
//! pointer a frame or two later than it could, and after a rest the first frames, which egui
//! repeats without news, fill the queue and hold up what the fingers did meanwhile. On the beat of
//! the screen there is one frame at a time, and all input since the last one is in it.
use crate::platform::ScreenClock;
use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::window::Window;

/// Beats in a row that nobody needed, after which the clock stops: half a second at 60 Hz.
/// Starting it again may cost a beat, so it does not stop between two moves of a hand.
const REST: u32 = 30;

/// A frame that no beat came for is drawn after this time all the same. The clock may
/// stand still while the window is covered or the screen sleeps, but boards load in the frames.
const LATE: Duration = Duration::from_millis(100);

/// How long a beat waits for the next step of a move that has none yet. Trackpads, and programs
/// that smooth a mouse wheel, send a step per refresh, about when the beat comes: without
/// waiting, some frames would show no step and the next ones two.
const GRACE: Duration = Duration::from_millis(4);

/// A move is over when no step came for this long.
const MOVING: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Draw,
    /// Draw with the next step, or once [`Beat::held`] is over.
    Hold,
    Wait,
    /// Stop the clock.
    Rest,
}

/// What the app and the clock tell each other; both live on the window's thread.
#[derive(Debug, Default)]
struct Beat {
    /// Since when a frame is wanted.
    wanted: Cell<Option<Instant>>,
    /// Beats since one was needed.
    idle: Cell<u32>,
    /// The last step of a move, and whether it still waits for its frame.
    step: Cell<Option<(Instant, bool)>>,
    /// Until when the wanted frame waits for a step.
    held: Cell<Option<Instant>>,
    /// The wanted frame loads more of a board.
    loads: Cell<bool>,
    /// A frame was wanted for [`LATE`] and no beat has come since.
    stopped: Cell<bool>,
}

impl Beat {
    /// Whether the clock has to be started.
    fn want(&self, now: Instant) -> bool {
        if self.wanted.get().is_none() {
            self.wanted.set(Some(now));
        }
        self.idle.replace(0) >= REST
    }

    /// Whether a frame waited for this step.
    fn step(&self, now: Instant) -> bool {
        self.step.set(Some((now, true)));
        self.held.take().is_some()
    }

    fn next(&self, now: Instant) -> Next {
        self.stopped.set(false);
        if self.wanted.get().is_some() {
            let step = self.step.get();
            let missed = step.is_some_and(|(at, waits)| !waits && now - at < MOVING);
            if !missed || self.held.get().is_some() {
                return Next::Draw;
            }
            self.held.set(Some(now + GRACE));
            return Next::Hold;
        }
        let idle = self.idle.get() + 1;
        self.idle.set(idle);
        if idle < REST {
            Next::Wait
        } else {
            Next::Rest
        }
    }

    fn begin(&self) {
        self.wanted.set(None);
        self.held.set(None);
        self.loads.set(false);
        self.step.set(self.step.get().map(|(at, _)| (at, false)));
    }

    fn due(&self) -> Option<Instant> {
        // Nobody sees the frames then, and a board in steps of 8 ms every `LATE` takes minutes.
        let at_once = self.stopped.get() && self.loads.get();
        let late = self.wanted.get()? + if at_once { Duration::ZERO } else { LATE };
        Some(self.held.get().map_or(late, |held| held.min(late)))
    }

    fn is_due(&self, now: Instant) -> bool {
        let due = self.due().is_some_and(|due| due <= now);
        // A frame that is held had a beat.
        if due && self.held.get().is_none() {
            self.stopped.set(true);
        }
        due
    }
}

pub struct Pace {
    window: Arc<Window>,
    beat: Rc<Beat>,
    /// Without one the window is drawn as soon as a frame is wanted.
    clock: Option<ScreenClock>,
}

impl Pace {
    /// With `clock` the window follows its screen, where the system has a clock for that.
    pub fn new(window: &Arc<Window>, clock: bool) -> Self {
        let beat = Rc::new(Beat::default());
        let on_beat = {
            let (beat, window) = (beat.clone(), window.clone());
            move || {
                let next = beat.next(Instant::now());
                if next == Next::Draw {
                    window.request_redraw();
                }
                next != Next::Rest
            }
        };
        Self {
            window: window.clone(),
            beat,
            clock: clock.then(|| ScreenClock::new(window, on_beat)).flatten(),
        }
    }

    /// Asks for a frame. Asking again before it is drawn changes nothing.
    pub fn want(&self) {
        let Some(clock) = &self.clock else {
            return self.window.request_redraw();
        };
        if self.beat.want(Instant::now()) {
            clock.start();
        }
    }

    /// [`Pace::want`] for a frame that loads more of a board: it goes on at full speed while the
    /// clock stands still.
    pub fn load(&self) {
        self.beat.loads.set(true);
        self.want();
    }

    /// The pointer moved, or something was scrolled or pinched.
    pub fn step(&self) {
        if self.beat.step(Instant::now()) {
            self.window.request_redraw();
        }
    }

    /// A frame begins: what comes from now on is for the next one.
    pub fn begin(&self) {
        self.beat.begin();
    }

    /// Asks for the frame that is due without another beat. Returns when to look again; to be
    /// called whenever the event loop is about to wait.
    pub fn wake(&self) -> Option<Instant> {
        let due = self.beat.due()?;
        if self.beat.is_due(Instant::now()) {
            self.window.request_redraw();
        }
        Some(due)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn a_wanted_frame_is_drawn_once_however_often_it_was_asked_for() {
        let (beat, start) = (Beat::default(), Instant::now());
        assert_eq!(beat.next(start), Next::Wait);
        assert_eq!(beat.due(), None);
        for at in [0, 2, 4] {
            assert!(!beat.want(start + ms(at)));
        }
        assert_eq!(beat.due(), Some(start + LATE), "counted from the first");
        assert_eq!(beat.next(start + ms(9)), Next::Draw);
        beat.begin();
        assert_eq!(beat.next(start + ms(25)), Next::Wait);
        assert_eq!(beat.due(), None);
    }

    #[test]
    fn the_clock_rests_after_half_a_second_and_starts_with_the_next_wish() {
        let (beat, now) = (Beat::default(), Instant::now());
        for _ in 1..REST {
            assert_eq!(beat.next(now), Next::Wait);
        }
        assert_eq!(beat.next(now), Next::Rest);
        assert!(beat.want(now), "a clock at rest has to be started");
        assert!(!beat.want(now), "once");
        assert_eq!(beat.next(now), Next::Draw);
        beat.begin();
        // A frame in between counts as use.
        for _ in 1..REST {
            assert_eq!(beat.next(now), Next::Wait);
        }
        assert!(!beat.want(now));
    }

    #[test]
    fn a_board_goes_on_loading_while_the_clock_stands_still() {
        let (beat, start) = (Beat::default(), Instant::now());
        let load = |at| {
            beat.loads.set(true);
            beat.want(at);
        };
        load(start);
        assert_eq!(beat.due(), Some(start + LATE), "a beat may still come");
        assert!(!beat.is_due(start + ms(99)));
        assert!(beat.is_due(start + LATE));
        beat.begin();
        // The window is covered: only a board that loads does not wait.
        let covered = start + ms(110);
        load(covered);
        assert!(beat.is_due(covered));
        beat.begin();
        beat.want(covered);
        assert_eq!(beat.due(), Some(covered + LATE));
        beat.begin();
        // It is seen again.
        load(covered);
        assert_eq!(beat.next(covered), Next::Draw);
        assert_eq!(beat.due(), Some(covered + LATE));
    }

    #[test]
    fn a_beat_waits_a_moment_for_the_step_of_a_move() {
        let (beat, start) = (Beat::default(), Instant::now());
        // The first step has its frame.
        assert!(!beat.step(start));
        beat.want(start);
        assert_eq!(beat.next(start + ms(1)), Next::Draw);
        beat.begin();
        // egui wants another one; the second step is a little late.
        beat.want(start + ms(3));
        let second = start + ms(17);
        assert_eq!(beat.next(second), Next::Hold);
        assert_eq!(beat.due(), Some(second + GRACE));
        assert!(beat.step(second + ms(1)), "the frame waited for it");
        beat.begin();
        // No third one: the frame is drawn when the time is over, or with the next beat.
        beat.want(second + ms(3));
        let third = start + ms(34);
        assert_eq!(beat.next(third), Next::Hold);
        assert_eq!(beat.next(third + ms(8)), Next::Draw);
        beat.begin();
        // The move is over.
        beat.want(third + ms(30));
        assert_eq!(beat.next(second + ms(1) + MOVING), Next::Draw);
    }

    #[test]
    fn steps_that_come_about_with_the_beat_are_shown_one_per_frame() {
        let (beat, start) = (Beat::default(), Instant::now());
        // Refreshes every 16 ms; a step at each, up to 2 ms early or late.
        let early_or_late = [0_i64, 1, -1, 2, -2, 2, 0, -1, 1, -2, 2, -1];
        let mut steps: Vec<u64> = (1..=early_or_late.len() as i64)
            .zip(early_or_late)
            .map(|(refresh, off)| (refresh * 16 + off) as u64)
            .collect();
        steps.reverse();
        let (mut waiting, mut frames) = (0, Vec::new());
        for at in 16..=200 {
            let now = start + ms(at);
            let mut draw = beat.due().is_some_and(|due| due <= now);
            if steps.last() == Some(&at) {
                steps.pop();
                waiting += 1;
                beat.want(now);
                draw |= beat.step(now);
            }
            draw |= at % 16 == 0 && beat.next(now) == Next::Draw;
            if draw {
                beat.begin();
                frames.push(std::mem::take(&mut waiting));
                // As egui does after input.
                beat.want(now);
            }
        }
        assert_eq!(frames[..12], [1; 12], "{frames:?}");
    }
}
