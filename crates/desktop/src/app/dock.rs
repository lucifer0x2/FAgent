//! When the Dock is given the app's picture.
//!
//! An app that is hidden leaves the Dock, and one that is shown gets a new tile, which has the
//! picture of the file it was started from (for a program without a bundle, a black square that
//! says "exec") until the app gives it another. The Dock keeps the old tile for about 550 ms,
//! though, beside a new one, and a picture that comes meanwhile goes to the old one and away with
//! it. Nothing tells the app, so it gives the picture again when the old tile must be gone.
use std::time::{Duration, Instant};

/// After the window was hidden: the old tile has just gone.
const OLD_TILE: Duration = Duration::from_millis(600);
/// After the window was shown: for a tile that was not there yet, for an old one that took a
/// little longer, and for a Dock that is busy.
const AGAIN: [Duration; 3] = [
    Duration::from_millis(100),
    Duration::from_millis(700),
    Duration::from_secs(3),
];

#[derive(Debug, Default)]
pub(super) struct Picture {
    hidden: Option<Instant>,
    /// When to give the picture again, the next time last.
    due: Vec<Instant>,
}

impl Picture {
    /// The app has a tile from now on, and gives it the picture for the first time.
    pub fn shown(&mut self, now: Instant) {
        let gone = self.hidden.map(|hidden| hidden + OLD_TILE);
        self.due = AGAIN.iter().map(|after| now + *after).collect();
        self.due.extend(gone.filter(|gone| *gone > now));
        self.due.sort_by(|a, b| b.cmp(a));
    }

    /// The app gives its tile up.
    pub fn hidden(&mut self, now: Instant) {
        self.hidden = Some(now);
        self.due.clear();
    }

    /// When to give the picture again.
    pub fn next(&self) -> Option<Instant> {
        self.due.last().copied()
    }

    /// Whether to give it now; counts as given.
    pub fn is_due(&mut self, now: Instant) -> bool {
        let before = self.due.len();
        self.due.retain(|due| *due > now);
        self.due.len() < before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How long the Dock keeps the tile of an app that left (macOS 26).
    const KEPT: Duration = Duration::from_millis(550);
    const STEP: Duration = Duration::from_millis(10);

    /// The times at which the picture is given again within ten seconds, looking every 10 ms.
    fn given(picture: &mut Picture, from: Instant) -> Vec<Duration> {
        let times = (0..1000).map(|step| STEP * step);
        times
            .filter(|after| picture.is_due(from + *after))
            .collect()
    }

    #[test]
    fn a_new_tile_gets_the_picture_as_soon_as_the_old_one_is_gone() {
        for hidden_for in (0..=KEPT.as_millis() as u64).step_by(10) {
            let hidden_for = Duration::from_millis(hidden_for);
            let (mut picture, start) = (Picture::default(), Instant::now());
            picture.shown(start);
            picture.hidden(start);
            let back = start + hidden_for;
            picture.shown(back);
            let given = given(&mut picture, back);
            let gone = KEPT - hidden_for;
            let first = given.iter().find(|after| **after > gone).unwrap();
            assert!(*first <= gone + Duration::from_millis(50), "{hidden_for:?}");
            assert_eq!(given.last(), Some(&AGAIN[2]), "for a Dock that is busy");
            assert_eq!(picture.next(), None, "nothing wakes the app after that");
        }
    }

    #[test]
    fn a_hidden_app_gives_no_picture() {
        let (mut picture, start) = (Picture::default(), Instant::now());
        assert_eq!(picture.next(), None);
        assert!(given(&mut picture, start).is_empty());
        picture.shown(start);
        picture.hidden(start);
        assert_eq!(picture.next(), None);
        assert!(given(&mut picture, start).is_empty());
    }

    #[test]
    fn every_time_it_is_shown_counts_anew() {
        let (mut picture, start) = (Picture::default(), Instant::now());
        for round in 0..10 {
            let now = start + Duration::from_secs(20) * round;
            picture.shown(now);
            // Hidden long ago, there is no old tile to wait for.
            assert_eq!(given(&mut picture, now), AGAIN);
            picture.hidden(now + Duration::from_secs(10));
        }
    }

    #[test]
    fn an_app_that_wakes_up_late_gives_it_once() {
        let (mut picture, start) = (Picture::default(), Instant::now());
        picture.shown(start);
        assert!(picture.is_due(start + AGAIN[1]));
        assert_eq!(picture.next(), Some(start + AGAIN[2]));
        assert!(!picture.is_due(start + AGAIN[1]));
    }
}
