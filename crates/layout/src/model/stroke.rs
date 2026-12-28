//! Box stroke: authored input (one value or 4 sides, one stroke or a list) and the
//! normalized scene form.
use crate::util::{err, finite};
use serde::{Deserialize, Deserializer, Serialize};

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
    /// `[on, off]` in px; requires one width and one color on every side. `null` or `[]`
    /// is solid.
    #[serde(
        default,
        deserialize_with = "dash_or_solid",
        skip_serializing_if = "Option::is_none"
    )]
    pub dash: Option<[f32; 2]>,
    /// This and `join` are for vectors: boxes have no ends, and corners of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<super::StrokeCap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<super::StrokeJoin>,
}

/// Scene stroke, normalized to 4 sides [top, right, bottom, left].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneStroke {
    pub color: [String; 4],
    pub width: [f32; 4],
    pub align: String,
    /// `[on, off]` in px, clockwise from the end of the top-left corner. Absent (and not
    /// serialized) for a solid stroke, so solid scenes keep their bytes; `[]` reads as solid.
    #[serde(
        default,
        deserialize_with = "dash_or_solid",
        skip_serializing_if = "Option::is_none"
    )]
    pub dash: Option<[f32; 2]>,
}

/// `[on, off]`, or `null`/`[]` for a solid stroke. `[]` is how an instance override clears
/// a master's dash: a JSON merge patch deletes a `null` but keeps an array.
pub(super) fn dash_or_solid<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[f32; 2]>, D::Error> {
    match Option::<Vec<f32>>::deserialize(d)?.as_deref() {
        None | Some([]) => Ok(None),
        Some(&[on, off]) => Ok(Some([on, off])),
        Some(v) => Err(serde::de::Error::invalid_length(
            v.len(),
            &"[on, off] or [] for solid",
        )),
    }
}

/// A dash the renderers accept: two finite lengths in 0 < v <= 10000 px.
pub fn valid_dash(dash: [f32; 2]) -> bool {
    dash.iter()
        .all(|v| v.is_finite() && *v > 0.0 && *v <= 10_000.0)
}

impl SceneStroke {
    /// The dash, when every side has the same width and color (the only form drawn dashed).
    pub fn uniform_dash(&self) -> Option<[f32; 2]> {
        let d = self.dash?;
        (self.width.iter().all(|w| *w == self.width[0])
            && self.color.iter().all(|c| *c == self.color[0]))
        .then_some(d)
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
            || !self.color.each().iter().all(|c| super::paint::solid(c))
            || !matches!(self.align(), "inside" | "center" | "outside")
            || self.dash.is_some_and(|d| {
                let (w, c) = (self.widths(), self.color.each());
                !valid_dash(d) || w.iter().any(|v| *v != w[0]) || c.iter().any(|v| *v != c[0])
            })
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
            dash: self.dash,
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
