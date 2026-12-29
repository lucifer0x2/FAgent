//! The authored `dash` of a stroke, on boxes and on vectors.
use fagent_vector::{Dashes, MAX_LENGTHS};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Lengths of dashes and gaps in turn: one to four pairs of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dash {
    lengths: [f32; MAX_LENGTHS],
    count: u8,
}

/// `dashOffset` goes this far in both directions.
pub const MAX_DASH_OFFSET: f32 = 100_000.0;

impl Dash {
    /// `None` for any other number of lengths. What they are is up to [`Dash::valid`].
    pub fn new(lengths: &[f32]) -> Option<Self> {
        if lengths.is_empty() || lengths.len() > MAX_LENGTHS || !lengths.len().is_multiple_of(2) {
            return None;
        }
        let mut own = [0.0; MAX_LENGTHS];
        own[..lengths.len()].copy_from_slice(lengths);
        Some(Self {
            lengths: own,
            count: lengths.len() as u8,
        })
    }

    pub fn lengths(&self) -> &[f32] {
        &self.lengths[..self.count.into()]
    }

    /// The first dash and the gap after it.
    pub fn first(&self) -> [f32; 2] {
        [self.lengths[0], self.lengths[1]]
    }

    /// Lengths that the renderers accept: finite, 0 < v <= 10000.
    pub fn valid(&self) -> bool {
        let mut lengths = self.lengths().iter();
        lengths.all(|v| v.is_finite() && *v > 0.0 && *v <= 10_000.0)
    }

    /// As it is drawn; `None` unless it is [`Dash::valid`].
    pub fn at(&self, offset: f32) -> Option<Dashes> {
        let lengths = self.lengths.map(f64::from);
        Dashes::new(&lengths[..self.count.into()], offset.into())
    }
}

/// `dashOffset` within its limits.
pub fn valid_dash_offset(offset: f32) -> bool {
    offset.is_finite() && offset.abs() <= MAX_DASH_OFFSET
}

impl Serialize for Dash {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.lengths().serialize(s)
    }
}

/// A pattern, or `null`/`[]` for a solid stroke. `[]` is how an instance override clears
/// a master's dash: a JSON merge patch deletes a `null` but keeps an array.
pub(super) fn dash_or_solid<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Dash>, D::Error> {
    let Some(lengths) = Option::<Vec<f32>>::deserialize(d)?.filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let wrong = || {
        let expected = "2, 4, 6 or 8 lengths of dashes and gaps, or [] for solid";
        serde::de::Error::invalid_length(lengths.len(), &expected)
    };
    Dash::new(&lengths).map(Some).ok_or_else(wrong)
}

/// The first pair of a pattern in a scene, where the rest of it has a field of its own.
pub(super) fn pair_or_solid<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[f32; 2]>, D::Error> {
    match Option::<Vec<f32>>::deserialize(d)?.as_deref() {
        None | Some([]) => Ok(None),
        Some(&[on, off]) => Ok(Some([on, off])),
        Some(v) => Err(serde::de::Error::invalid_length(
            v.len(),
            &"[on, off] or [] for solid",
        )),
    }
}

pub(super) fn whole_or_none<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<Box<Dash>>, D::Error> {
    Ok(dash_or_solid(d)?.map(Box::new))
}
