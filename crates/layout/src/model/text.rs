//! Browser measurement wire contract. Defaults permit old cache fixtures to deserialize.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// OpenType features by their tags, or variation axes.
pub type Tags<T> = BTreeMap<String, T>;

/// Most features one text sets.
pub const MAX_FEATURES: usize = 16;
/// Most axes one text sets.
pub const MAX_AXES: usize = 8;
/// The largest value of a feature: shapers keep eight bits, so 256 would be 0.
pub const MAX_FEATURE_VALUE: u16 = 255;
/// Axes with a property of their own: `fontWeight`, `fontStyle` and `fontSize`.
pub const OWN_AXES: [&str; 3] = ["wght", "ital", "opsz"];

/// Four printable ASCII characters, as OpenType has them.
pub fn valid_tag(tag: &str) -> bool {
    tag.len() == 4 && tag.bytes().all(|b| (0x20..=0x7e).contains(&b))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasureRequest {
    pub key: String,
    pub text: String,
    pub font_id: String,
    pub font_hash: String,
    pub family: String,
    pub weight: u16,
    pub style: String,
    pub font_size: f32,
    pub line_height: f32,
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_transform: Option<String>,
    /// Authored `maxLines`; a measurer returns at most this many lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_lines: Option<u32>,
    /// Only `Some("ellipsis")`, and only with `max_lines`: end a cut last line with a marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_overflow: Option<String>,
    #[serde(default, skip_serializing_if = "Tags::is_empty")]
    pub font_features: Tags<u16>,
    #[serde(default, skip_serializing_if = "Tags::is_empty")]
    pub font_variations: Tags<f32>,
    /// Asks for [`TextLine::gaps`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink_band: Option<super::InkBand>,
}

impl MeasureRequest {
    /// What it asks for that `m` does not have: a browser's measurer knows none of it.
    pub(crate) fn not_applied(&self, m: &Measurement) -> Vec<&'static str> {
        let asked = [
            ("fontFeatures", !self.font_features.is_empty(), m.typed),
            ("fontVariations", !self.font_variations.is_empty(), m.typed),
            ("skipInk", self.ink_band.is_some(), m.gaps),
        ];
        let lacking = asked.into_iter().filter(|(_, asked, had)| *asked && !had);
        lacking.map(|(setting, ..)| setting).collect()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TextLine {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    #[serde(default, rename = "inkBounds", skip_serializing_if = "Option::is_none")]
    pub ink_bounds: Option<super::Bounds>,
    /// From and to, px from the line's origin, in order: where an underline makes room for ink.
    #[serde(default, skip_serializing_if = "<[_]>::is_empty")]
    pub gaps: Box<[[f32; 2]]>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Measurement {
    pub width: f32,
    pub height: f32,
    pub lines: Vec<TextLine>,
    #[serde(default)]
    pub ascent: f32,
    #[serde(default)]
    pub missing: Vec<u32>,
    #[serde(default)]
    pub coverage_unavailable: bool,
    /// The lines were measured with the `fontFeatures` and `fontVariations` of the request. Only said
    /// when it has any.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub typed: bool,
    /// The lines have the [`TextLine::gaps`] that `inkBand` asks for. Only said when there is one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gaps: bool,
    /// Those of the request that the face does not have.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing_features: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing_axes: Vec<String>,
}
pub type MeasureCache = BTreeMap<String, Measurement>;
