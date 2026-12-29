//! Shadow defaults normalize only at the scene boundary, keeping authored props intact.
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shadow {
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub blur: f32,
    #[serde(default)]
    pub spread: f32,
    pub color: String,
    #[serde(default)]
    pub inset: bool,
}
/// Most shadows of a text.
pub const MAX_TEXT_SHADOWS: usize = 4;
impl Shadow {
    /// Finite offsets, blur and spread inside the scene limits, with a solid color.
    pub fn valid(&self) -> bool {
        [
            (self.x, -10000., 10000.),
            (self.y, -10000., 10000.),
            (self.blur, 0., 1000.),
            (self.spread, -1000., 1000.),
        ]
        .into_iter()
        .all(|(v, min, max)| v.is_finite() && (min..=max).contains(&v))
            && super::paint::solid(&self.color)
    }
    /// [`Shadow::valid`] for a text: its glyphs cannot spread, and nothing is inside them.
    pub fn valid_on_text(&self) -> bool {
        self.valid() && self.spread == 0.0 && !self.inset
    }
}
