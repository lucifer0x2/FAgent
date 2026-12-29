//! How often something happened within the last minute.
use std::time::{Duration, Instant};

const LATELY: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub struct Lately(Vec<Instant>);

impl Lately {
    pub fn count(&mut self, now: Instant) -> usize {
        self.0.retain(|at| now.duration_since(*at) < LATELY);
        self.0.len()
    }

    /// It happens now. Returns how often it did, this time included.
    pub fn add(&mut self, now: Instant) -> usize {
        self.0.push(now);
        self.count(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_minute_counts() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut lately = Lately::default();
        assert_eq!([0, 10, 59].map(|second| lately.add(at(second))), [1, 2, 3]);
        assert_eq!(lately.count(at(60)), 2);
        assert_eq!(lately.add(at(75)), 2);
        assert_eq!(lately.count(at(200)), 0);
    }
}
