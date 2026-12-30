//! Strokes: the authored input (one value or 4 sides, one paint for all of them, one stroke or a
//! list) and the normalized scene forms, that of a box and that of a text's glyphs.
use super::dash::{Dash, dash_or_solid, pair_or_solid, valid_dash_offset, whole_or_none};
use super::{Paint, StrokeCap};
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

/// What a stroke is painted with.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StrokeColor {
    Sides(Sides<String>),
    /// One paint that is no solid, for every side, over the node's box.
    Paint(Paint),
}

impl StrokeColor {
    fn check(&self) -> Result<(), super::LayoutError> {
        match self {
            Self::Sides(s)
                if s.valid_shape() && s.each().iter().all(|c| super::paint::solid(c)) =>
            {
                Ok(())
            }
            Self::Sides(_) => Err(err("Invalid stroke")),
            Self::Paint(paint) => paint.check(),
        }
    }
    /// The color of each side: for a paint its mean, which is what a renderer that only knows
    /// colors draws.
    fn sides(&self) -> [String; 4] {
        match self {
            Self::Sides(s) => s.each(),
            Self::Paint(paint) => std::array::from_fn(|_| mean(paint)),
        }
    }
    fn uniform(&self) -> bool {
        let sides = self.sides();
        sides.iter().all(|c| *c == sides[0])
    }
}

/// One color for all of `paint`: the premultiplied mean of its stops, a neutral gray for a paint
/// without any.
fn mean(paint: &Paint) -> String {
    if let Paint::Solid(color) = paint {
        return color.clone();
    }
    let stops = paint.stops();
    if stops.is_empty() {
        return "#c8ccd2".into();
    }
    let mut sum = [0.0_f32; 4];
    for [r, g, b, a] in stops.iter().filter_map(|(_, c)| rgba(c)) {
        for (sum, v) in sum.iter_mut().zip([r * a, g * a, b * a, a]) {
            *sum += v;
        }
    }
    let [r, g, b, a] = sum;
    let color = [r, g, b].map(|v| if a > 0.0 { v / a } else { 0.0 });
    let [r, g, b, a] = [color[0], color[1], color[2], a / stops.len() as f32 * 255.0]
        .map(|v| v.round().clamp(0.0, 255.0) as u8);
    match a {
        255 => format!("#{r:02x}{g:02x}{b:02x}"),
        _ => format!("#{r:02x}{g:02x}{b:02x}{a:02x}"),
    }
}

/// Channels 0..255 and alpha 0..1 of a hex color.
fn rgba(hex: &str) -> Option<[f32; 4]> {
    let digits = hex.strip_prefix('#')?;
    let short = digits.len() <= 4;
    let channel = |i: usize| {
        let value = match short {
            true => u8::from_str_radix(digits.get(i..=i)?, 16).ok()? * 17,
            false => u8::from_str_radix(digits.get(2 * i..2 * i + 2)?, 16).ok()?,
        };
        Some(f32::from(value))
    };
    let alpha = if [4, 8].contains(&digits.len()) {
        channel(3)? / 255.0
    } else {
        1.0
    };
    Some([channel(0)?, channel(1)?, channel(2)?, alpha])
}

/// Resolved authored `stroke`: literal colors and widths, defaults not yet applied.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StrokeInput {
    pub color: StrokeColor,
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
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneStroke {
    /// With a `paint` its mean color, four times.
    pub color: [String; 4],
    /// What every side is painted with, over the node's box (not serialized for colors).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paint: Option<Box<Paint>>,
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
    fn uniform_width(&self) -> bool {
        let width = self.widths();
        width.iter().all(|w| *w == width[0])
    }
    pub(crate) fn check(&self) -> Result<(), super::LayoutError> {
        self.color.check()?;
        if self.width.as_ref().is_some_and(|w| !w.valid_shape())
            || !self
                .widths()
                .into_iter()
                .all(|w| finite(w) && w <= 100_000.0)
            || !matches!(self.align(), "inside" | "center" | "outside")
            || (self.dash)
                .is_some_and(|d| !d.valid() || !self.uniform_width() || !self.color.uniform())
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
            color: self.color.sides(),
            paint: match &self.color {
                StrokeColor::Sides(_) | StrokeColor::Paint(Paint::Solid(_)) => None,
                StrokeColor::Paint(paint) => Some(Box::new(paint.clone())),
            },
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
    /// [`StrokeProp::check`] for a text: one stroke with one width and one paint, not dashed.
    pub(crate) fn check_text(&self) -> Result<(), super::LayoutError> {
        self.check()?;
        let plain = |s: &StrokeInput| s.uniform_width() && s.color.uniform() && s.dash.is_none();
        match self.entries() {
            [] => Ok(()),
            [one] if plain(one) => Ok(()),
            _ => Err(err("Text takes one stroke with one width and one paint")),
        }
    }
    /// The scene form on a text; `None` when nothing is painted.
    pub fn text_scene(&self) -> Option<TextStroke> {
        let stroke = self.entries().first()?;
        let width = stroke.widths()[0];
        (width > 0.0).then(|| TextStroke {
            paint: match &stroke.color {
                StrokeColor::Sides(s) => Paint::Solid(s.each()[0].clone()),
                StrokeColor::Paint(paint) => paint.clone(),
            },
            width,
            align: stroke.align.as_deref().unwrap_or("outside").into(),
        })
    }
    /// The scene `stroke` (first painted entry) and `extraStrokes` (the other painted ones).
    pub fn scene(&self) -> (Option<SceneStroke>, Vec<SceneStroke>) {
        let mut painted = self.entries().iter().filter_map(StrokeInput::scene);
        (painted.next(), painted.collect())
    }
}

/// The outline of a text's glyphs. It is a scene field of its own because `stroke` is the border of
/// a box to every renderer that knows it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TextStroke {
    /// Over the node's box, like the fill, or over that with the outline ([`Paint::is_stretched`]).
    pub paint: Paint,
    pub width: f32,
    /// `outside` (the default for text) is painted under the glyphs, `center` and `inside` over them.
    pub align: String,
}
impl TextStroke {
    /// How far it goes out from the glyphs, px.
    pub fn reach(&self) -> f64 {
        let width = f64::from(self.width);
        match self.align.as_str() {
            "outside" => width,
            "center" => width / 2.0,
            _ => 0.0,
        }
    }
}
