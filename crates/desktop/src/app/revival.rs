//! When the GPU half of the window has to be made anew, when it may be, and when the app gives up.
use crate::lately::Lately;
use std::time::{Duration, Instant};

/// Between two tries. A driver that restarts takes a moment, and a panic that comes back with the
/// next frame must not keep the app busy.
pub(super) const EVERY: Duration = Duration::from_secs(1);
/// A driver may take the GPU away more than once. After so many tries within a minute there is
/// none to be had.
const TRIES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    /// A panic in the middle of its work, for which a project was blamed.
    Panic,
    /// The GPU is gone, or there was none to make it on.
    Lost,
}

/// What to do about a GPU half that cannot be used.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Turn {
    /// Make it anew.
    Now,
    /// Not before.
    At(Instant),
    Never,
}

#[derive(Debug, Default)]
pub(super) struct Revival {
    /// Why nothing of the GPU half may be used any more, not even for a window that is hidden and
    /// shown meanwhile. Only [`Revival::done`] ends it.
    cause: Option<Cause>,
    last: Option<Instant>,
    /// The tries that a lost GPU took. A project that panics again and again is no reason to give
    /// the app up.
    lost: Lately,
}

impl Revival {
    /// After a panic that a project took the blame for.
    pub fn broke(&mut self) {
        self.cause.get_or_insert(Cause::Panic);
    }

    /// The GPU is gone, or could not be set up.
    pub fn lost(&mut self) {
        self.cause = Some(Cause::Lost);
    }

    /// Before a frame: whether the GPU half has to be made anew first. A window on screen that
    /// could not get a surface needs that, too.
    pub fn check(&mut self, is_lost: bool, has_surface: bool) -> bool {
        if is_lost || (!has_surface && !self.is_due()) {
            self.lost();
        }
        self.is_due()
    }

    /// The GPU half must not be used.
    pub fn is_due(&self) -> bool {
        self.cause.is_some()
    }

    pub fn turn(&mut self, now: Instant) -> Turn {
        let next = self.last.map(|last| last + EVERY);
        if let Some(next) = next.filter(|next| *next > now) {
            return Turn::At(next);
        }
        if self.cause == Some(Cause::Lost) {
            if self.lost.count(now) == TRIES {
                return Turn::Never;
            }
            self.lost.add(now);
        }
        self.last = Some(now);
        Turn::Now
    }

    /// There is a new one.
    pub fn done(&mut self) {
        self.cause = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every second something happens to a new GPU half; what became of the tries.
    fn tries(count: u32, happens: impl Fn(&mut Revival, u32)) -> Vec<Turn> {
        let (mut revival, start) = (Revival::default(), Instant::now());
        let turns = (0..count).map(|number| {
            happens(&mut revival, number);
            let turn = revival.turn(start + EVERY * number);
            revival.done();
            turn
        });
        turns.collect()
    }

    #[test]
    fn a_project_that_panics_does_not_use_up_the_tries_of_a_lost_gpu() {
        let is_now = |turn: &Turn| *turn == Turn::Now;
        assert!(tries(50, |revival, _| revival.broke()).iter().all(is_now));
        let turns = tries(9, |revival, _| revival.lost());
        assert!(turns[..8].iter().all(is_now));
        assert_eq!(turns[8], Turn::Never);
        // Seven of each.
        let turns = tries(14, |revival, number| match number % 2 {
            0 => revival.broke(),
            _ => revival.lost(),
        });
        assert!(turns.iter().all(is_now));
        // Once a minute is no trouble.
        let (mut revival, start) = (Revival::default(), Instant::now());
        for minute in 0..20 {
            revival.lost();
            let now = start + Duration::from_secs(60) * minute;
            assert_eq!(revival.turn(now), Turn::Now);
            revival.done();
        }
    }

    #[test]
    fn there_is_a_pause_between_two_tries_whatever_the_reason() {
        for happens in [Revival::broke, Revival::lost] {
            let (mut revival, start) = (Revival::default(), Instant::now());
            happens(&mut revival);
            assert_eq!(revival.turn(start), Turn::Now);
            revival.done();
            happens(&mut revival);
            // Every move of the mouse asks for a frame.
            for wait in [0, 1, 999] {
                let now = start + Duration::from_millis(wait);
                assert_eq!(revival.turn(now), Turn::At(start + EVERY));
            }
            assert_eq!(revival.turn(start + EVERY), Turn::Now);
        }
    }

    #[test]
    fn what_broke_is_not_used_again_until_there_is_a_new_one() {
        let (mut revival, start) = (Revival::default(), Instant::now());
        assert!(!revival.check(false, true) && !revival.is_due());
        revival.broke();
        // Hidden and shown, or shown by a second launch: it has no surface, and gets none.
        assert!(revival.is_due());
        assert!(revival.check(false, false));
        assert_eq!(revival.turn(start), Turn::Now);
        // There was no GPU to be had: from now on that is what is wrong.
        revival.lost();
        for number in 1..8 {
            assert!(revival.is_due());
            assert_eq!(revival.turn(start + EVERY * number), Turn::Now);
        }
        revival.done();
        assert!(!revival.is_due() && !revival.check(false, true));
        // A window on screen without a surface, and a GPU that went away.
        assert!(revival.check(false, false));
        revival.done();
        assert!(revival.check(true, true) && revival.is_due());
    }
}
