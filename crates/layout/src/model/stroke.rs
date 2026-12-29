//! Box stroke: authored input (one value or 4 sides, one stroke or a list) and the
//! normalized scene form.
use super::StrokeCap;
use super::dash::{Dash, dash_or_solid, pair_or_solid, valid_dash_offset, whole_or_none};
use crate::util::{err, finite};
use fagent_vector::Dashes;
use serde::{Deserialize, Serialize};

/// One value for every side, or exactly 4 in CSS order [top, right, bottom, left].
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Sides<T> {
    All(T),
    Each([T; 4]),
    Short(Vec<T>),
}

impl<T: Clone> Sides<T> {
    pub fn each(&self) -> [T; 4] {
        match self {
            Self::All(v) => [v.clone(), v.clone(), v.clone(), v.clone()],
            Self::Each(v) => v.clone(),
            Self::Short(v) => expand_quad(v).expect("quad length validated before layout"),
        }
    }
    pub fn valid_shape(&self) -> bool {
        !matches!(self, Self::Short(v) if !(1..=4).contains(&v.len()))
    }
}
pub(super) fn expand_quad<T: Clone>(v: &[T]) -> Option<[T; 4]> {
    Some(match v {
        [a] => [a.clone(), a.clone(), a.clone(), a.clone()],
        [a, b] => [a.clone(), b.clone(), a.clone(), b.clone()],
        [a, b, c] => [a.clone(), b.clone(), c.clone(), b.clone()],
        [a, b, c, d] => [a.clone(), b.clone(), c.clone(), d.clone()],
        _ => return None,
    })
}

/// Resolved authored `stroke`: literal colors and widths, defaults not yet applied.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StrokeInput {
    pub color: Sides<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<Sides<f32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    /// Lengths of dashes and gaps in turn, px; requires one width and one color on every side.
    /// `null` or `[]` is solid.
    #[serde(
        default,
        deserialize_with = "dash_or_solid",
        skip_serializing_if = "Option::is_none"
    )]
    pub dash: Option<Dash>,
    /// How far into the pattern the stroke begins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash_offset: Option<f32>,
    /// Of the dashes of a box, and of every end of a vector's path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<StrokeCap>,
    /// This and `miter_limit` are for vectors: boxes have corners of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<super::StrokeJoin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub miter_limit: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taper: Option<super::Taper>,
}

/// Scene stroke, normalized to 4 sides [top, right, bottom, left].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneStroke {
    pub color: [String; 4],
    pub width: [f32; 4],
    pub align: String,
    /// The first dash and the gap after it in px, clockwise from the end of the top-left corner.
    /// Absent (and not serialized) for a solid stroke, so solid scenes keep their bytes; `[]` reads
    /// as solid.
    #[serde(
        default,
        deserialize_with = "pair_or_solid",
        skip_serializing_if = "Option::is_none"
    )]
    pub dash: Option<[f32; 2]>,
    /// The whole pattern where `dash` is only the beginning of it.
    #[serde(
        default,
        deserialize_with = "whole_or_none",
        skip_serializing_if = "Option::is_none"
    )]
    pub dashes: Option<Box<Dash>>,
    /// How far into the pattern the stroke begins. This and `cap` are only there with a `dash`.
    #[serde(default, skip_serializing_if = "super::is_zero")]
    pub dash_offset: f32,
    /// How a dash ends, within the ring; `butt` (not serialized) when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<StrokeCap>,
}

impl SceneStroke {
    /// The pattern, when every side has the same width and color (the only form drawn dashed).
    pub fn uniform_dash(&self) -> Option<Dashes> {
        let first = self.dash?;
        (self.width.iter().all(|w| *w == self.width[0])
            && self.color.iter().all(|c| *c == self.color[0]))
        .then(|| match self.dashes.as_deref() {
            Some(all) => all.at(self.dash_offset),
            None => Dash::new(&first)?.at(self.dash_offset),
        })?
    }
    /// Whether what it says of dashes holds together: `dash` begins `dashes`, and nothing is there
    /// without it.
    pub fn valid_dash(&self) -> bool {
        let Some(first) = self.dash else {
            return self.dashes.is_none() && self.cap.is_none() && self.dash_offset == 0.0;
        };
        let whole = self.dashes.as_deref();
        whole.is_none_or(|all| all.valid() && all.first() == first)
            && Dash::new(&first).is_some_and(|dash| dash.valid())
            && valid_dash_offset(self.dash_offset)
            && self.uniform_dash().is_some()
    }
}

impl StrokeInput {
    pub fn widths(&self) -> [f32; 4] {
        self.width.as_ref().map_or([1.0; 4], Sides::each)
    }
    pub fn align(&self) -> &str {
        self.align.as_deref().unwrap_or("inside")
    }
    pub(crate) fn check(&self) -> Result<(), super::LayoutError> {
        if !self.color.valid_shape()
            || self.width.as_ref().is_some_and(|w| !w.valid_shape())
            || !self
                .widths()
                .into_iter()
                .all(|w| finite(w) && w <= 100_000.0)
            || !self.color.each().iter().all(|c| super::fill::solid(c))
            || !matches!(self.align(), "inside" | "center" | "outside")
            || self.dash.is_some_and(|d| {
                let (w, c) = (self.widths(), self.color.each());
                !d.valid() || w.iter().any(|v| *v != w[0]) || c.iter().any(|v| *v != c[0])
            })
            || !self.dash_offset.is_none_or(valid_dash_offset)
        {
            return Err(err("Invalid stroke"));
        }
        Ok(())
    }
    /// The scene form, or `None` when every side is 0 so stroke-less scenes stay unchanged.
    pub fn scene(&self) -> Option<SceneStroke> {
        let width = self.widths();
        width.iter().any(|w| *w > 0.0).then(|| SceneStroke {
            color: self.color.each(),
            width,
            align: self.align().into(),
            dash: self.dash.map(|dash| dash.first()),
            dashes: self
                .dash
                .filter(|dash| dash.lengths().len() > 2)
                .map(Box::new),
            dash_offset: self.dash.and(self.dash_offset).unwrap_or(0.0),
            cap: self
                .dash
                .and(self.cap)
                .filter(|cap| *cap != StrokeCap::Butt),
        })
    }
    /// Space an inside stroke takes from the content box, like a CSS border [t, r, b, l].
    pub fn inside_insets(&self) -> [f32; 4] {
        if self.align() == "inside" {
            self.widths()
        } else {
            [0.0; 4]
        }
    }
}

/// Most strokes one node takes; the scene carries the first and up to 3 `extraStrokes`.
pub const MAX_STROKES: usize = 4;

/// Authored `stroke`: one stroke, or a list painted in order, bottom first. A single object
/// serializes exactly as before, so existing inputs keep their hash (`sourceSceneKey`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StrokeProp {
    // `Many` first: a derived struct also deserializes from a JSON array. An array that is
    // not a list of strokes (`["#000", 2]`) still falls back to a positional `One`, as a
    // direct `StrokeInput` read did before lists; scene-input rejects it on stored paths.
    Many(Vec<StrokeInput>),
    One(StrokeInput),
}

impl StrokeProp {
    pub fn entries(&self) -> &[StrokeInput] {
        match self {
            Self::Many(v) => v,
            Self::One(s) => std::slice::from_ref(s),
        }
    }
    pub(crate) fn check(&self) -> Result<(), super::LayoutError> {
        if self.entries().len() > MAX_STROKES {
            return Err(err("Invalid stroke"));
        }
        self.entries().iter().try_for_each(StrokeInput::check)
    }
    /// Per-side maximum of the inside entries' widths: entries overlap at the edge.
    pub fn inside_insets(&self) -> [f32; 4] {
        self.entries().iter().fold([0.0; 4], |acc, s| {
            let w = s.inside_insets();
            std::array::from_fn(|i| acc[i].max(w[i]))
        })
    }
    /// The scene `stroke` (first painted entry) and `extraStrokes` (the other painted ones).
    pub fn scene(&self) -> (Option<SceneStroke>, Vec<SceneStroke>) {
        let mut painted = self.entries().iter().filter_map(StrokeInput::scene);
        (painted.next(), painted.collect())
    }
}
