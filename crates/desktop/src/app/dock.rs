//! When the Dock is given the app's picture.
//!
//! An app that is hidden leaves the Dock, and one that is shown gets a new tile, which has the
//! picture of the file it was started from (for a program without a bundle, a black square that
//! says "exec") until the app gives it another. The Dock keeps the old tile for about 550 ms,
//! though, and a picture that comes meanwhile goes to that one and away with it. Nothing tells the
//! app, so it gives the picture again when the old tile must be gone.
use std::time::{Duration, Instant};

/// After the window was shown: for a tile that was not there yet, for an old one that was still
/// there, and for a Dock that is busy.
const AGAIN: [Duration; 3] = [
    Duration::from_millis(100),
    Duration::from_millis(700),
    Duration::from_secs(3),
];

#[derive(Debug, Default)]
pub(super) struct Picture {
    /// Since when the app has a tile, and how often it gave the picture again.
    shown: Option<(Instant, usize)>,
}

impl Picture {
    /// The app has a tile from now on, and gives it the picture for the first time.
    pub fn shown(&mut self, now: Instant) {
        self.shown = Some((now, 0));
    }

    /// The app has no tile any more.
    pub fn hidden(&mut self) {
        self.shown = None;
    }

    /// When to give the picture again.
    pub fn next(&self) -> Option<Instant> {
        let (shown, given) = self.shown?;
        AGAIN.get(given).map(|after| shown + *after)
    }

    /// Whether to give it now; counts as given.
    pub fn is_due(&mut self, now: Instant) -> bool {
        let is_due = self.next().is_some_and(|next| next <= now);
        if let Some((_, given)) = self.shown.as_mut().filter(|_| is_due) {
            *given += 1;
        }
        is_due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How long the Dock keeps the tile of an app that left (macOS 26).
    const KEPT: Duration = Duration::from_millis(550);

    /// The times at which the picture is given again within ten seconds, looking every 10 ms.
    fn given(picture: &mut Picture, from: Instant) -> Vec<Duration> {
        let times = (0..1000).map(|step| Duration::from_millis(10) * step);
        times
            .filter(|after| picture.is_due(from + *after))
            .collect()
    }

    #[test]
    fn a_new_tile_gets_the_picture_when_the_old_one_is_gone() {
        let (mut picture, start) = (Picture::default(), Instant::now());
        picture.shown(start);
        picture.hidden();
        // At once, the worst case.
        picture.shown(start);
        assert_eq!(picture.next(), Some(start + AGAIN[0]));
        let given = given(&mut picture, start);
        assert_eq!(given, AGAIN);
        assert!(given[1] > KEPT && given[1] < Duration::from_secs(1));
        assert_eq!(picture.next(), None, "nothing wakes the app after that");
    }

    #[test]
    fn a_hidden_app_gives_no_picture() {
        let (mut picture, start) = (Picture::default(), Instant::now());
        assert_eq!(picture.next(), None);
        assert!(given(&mut picture, start).is_empty());
        picture.shown(start);
        picture.hidden();
        assert_eq!(picture.next(), None);
        assert!(given(&mut picture, start).is_empty());
    }

    #[test]
    fn every_time_it_is_shown_counts_anew() {
        let (mut picture, start) = (Picture::default(), Instant::now());
        for round in 0..10 {
            let now = start + Duration::from_secs(20) * round;
            picture.shown(now);
            assert_eq!(given(&mut picture, now), AGAIN);
            picture.hidden();
        }
    }
}
