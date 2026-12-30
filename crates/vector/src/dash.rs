//! Dash patterns, along paths and around boxes alike.
use kurbo::Cap;

/// Lengths of a pattern, at most: four dashes, each with the gap after it.
pub const MAX_LENGTHS: usize = 8;

/// The lengths of dashes and gaps in turn, and where in them a line begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dashes {
    lengths: [f64; MAX_LENGTHS],
    count: usize,
    offset: f64,
}

impl Dashes {
    /// `lengths` is 2, 4, 6 or 8 numbers greater than 0. `offset` is as far as a line is into them
    /// where it begins, of any size and sign, as in SVG.
    pub fn new(lengths: &[f64], offset: f64) -> Option<Self> {
        let is_length = |v: &f64| v.is_finite() && *v > 0.0;
        let pairs =
            (1..=MAX_LENGTHS / 2).contains(&(lengths.len() / 2)) && lengths.len().is_multiple_of(2);
        if !(pairs && lengths.iter().all(is_length) && offset.is_finite()) {
            return None;
        }
        let mut own = [0.0; MAX_LENGTHS];
        own[..lengths.len()].copy_from_slice(lengths);
        let mut dashes = Self {
            lengths: own,
            count: lengths.len(),
            offset: 0.0,
        };
        dashes.offset = dashes.within(offset);
        Some(dashes)
    }

    pub fn lengths(&self) -> &[f64] {
        &self.lengths[..self.count]
    }

    /// From 0 to less than the [`Dashes::period`].
    pub fn offset(&self) -> f64 {
        self.offset
    }

    pub fn period(&self) -> f64 {
        self.lengths().iter().sum()
    }

    /// `offset` in the first period. One at the end of a dash or a gap, give or take what rounding
    /// makes of it, is in the next one: a dash of no length would still have its caps. None at all is
    /// where the first dash begins, however short that is.
    fn within(&self, offset: f64) -> f64 {
        let period = self.period();
        let offset = offset.rem_euclid(period);
        if offset == 0.0 {
            return 0.0;
        }
        let mut end = 0.0;
        for length in self.lengths() {
            end += length;
            if (offset - end).abs() < 1e-6 * period {
                return if end < period {
                    end + 1e-9 * period
                } else {
                    0.0
                };
            }
        }
        offset
    }

    /// About how many dashes there are on a line this long.
    pub fn along(&self, length: f64) -> f64 {
        (length / self.period()).ceil() * (self.count / 2) as f64
    }

    /// What is left of the first dash where a line begins, 0 in a gap.
    pub fn first(&self) -> f64 {
        let mut end = 0.0;
        for (i, length) in self.lengths().iter().enumerate() {
            end += length;
            if self.offset < end {
                return if i % 2 == 0 { end - self.offset } else { 0.0 };
            }
        }
        0.0
    }

    /// How much of a line `width` wide they cover, with their caps.
    pub fn share(&self, cap: Cap, width: f64) -> f64 {
        let caps = match cap {
            Cap::Butt => 0.0,
            Cap::Square => width,
            // Two half circles, as long as they are wide on average.
            Cap::Round => width * std::f64::consts::FRAC_PI_4,
        };
        let covered = self.lengths().chunks(2).map(|pair| {
            let [on, off] = [pair[0], pair[1]];
            (on + caps).min(on + off)
        });
        covered.sum::<f64>() / self.period()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_up_to_four_pairs_of_lengths() {
        for count in 0..=10 {
            let lengths = vec![2.0; count];
            let is_pattern = matches!(count, 2 | 4 | 6 | 8);
            assert_eq!(Dashes::new(&lengths, 0.0).is_some(), is_pattern, "{count}");
        }
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(Dashes::new(&[4.0, bad], 0.0), None);
        }
        assert_eq!(Dashes::new(&[4.0, 2.0], f64::NAN), None);
    }

    #[test]
    fn a_line_may_begin_anywhere_in_the_pattern() {
        let at = |offset: f64| Dashes::new(&[6.0, 2.0, 1.0, 3.0], offset).unwrap();
        for (offset, within, first) in [
            (0.0, 0.0, 6.0),
            (2.5, 2.5, 3.5),
            (7.0, 7.0, 0.0),
            (8.25, 8.25, 0.75),
            (14.5, 2.5, 3.5),
            (-1.0, 11.0, 0.0),
            (-12.0, 0.0, 6.0),
        ] {
            assert_eq!((at(offset).offset(), at(offset).first()), (within, first));
        }
        // At the end of a dash there is no dash, whichever way it was rounded.
        for offset in [6.0, 6.0 - 1e-9, 6.0 + 1e-9, -6.0] {
            assert_eq!(at(offset).first(), 0.0, "{offset}");
        }
        for offset in [8.0, 8.0 - 1e-9, 12.0 - 1e-9, 24.0] {
            let whole = if offset < 9.0 { 1.0 } else { 6.0 };
            assert!((at(offset).first() - whole).abs() < 1e-6, "{offset}");
        }
    }

    /// A dot, which is a dash that round caps make, is shorter than what rounding may take.
    #[test]
    fn a_line_that_begins_with_a_dot_has_it() {
        for lengths in [[0.01, 10_000.0], [1e-5, 12.0], [1e-7, 1.0]] {
            for offset in [0.0, -0.0] {
                let dashes = Dashes::new(&lengths, offset).unwrap();
                assert_eq!(dashes.offset(), 0.0, "{lengths:?}");
                assert_eq!(dashes.first(), lengths[0], "{lengths:?}");
            }
        }
    }

    #[test]
    fn caps_count_for_what_is_covered_until_they_meet() {
        let share = |cap: Cap, width: f64| {
            Dashes::new(&[4.0, 4.0, 1.0, 1.0], 0.0)
                .unwrap()
                .share(cap, width)
        };
        assert_eq!(share(Cap::Butt, 2.0), 0.5);
        // Two units more on the first dash, and the other gap is full.
        assert_eq!(share(Cap::Square, 2.0), 0.8);
        assert_eq!(share(Cap::Round, 100.0), 1.0);
        let round = share(Cap::Round, 1.0);
        assert!(round > 0.5 && round < share(Cap::Square, 1.0), "{round}");
    }
}
