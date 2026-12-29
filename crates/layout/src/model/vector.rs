//! What a node of kind `vector` draws: path data in view box units, and its paint. The authored
//! `path` and the scene's `vector` share the form of an entry; paint is inherited only when it is
//! drawn ([`SceneVector::paints`]), because a state may replace the node's after layout.
use super::dash::{Dash, dash_or_solid, valid_dash_offset};
use super::fill::solid;
use super::{Gradient, Paint};
use fagent_vector::{MITER_LIMIT, Op, ViewBox, kurbo, limits};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A vector that nobody gave a paint is filled like text.
const DEFAULT_FILL: &str = "#182230";
/// A paint that is stated and draws nothing.
const NONE: &str = "none";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FillRule {
    #[default]
    Nonzero,
    Evenodd,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StrokeCap {
    Butt,
    #[default]
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StrokeJoin {
    Miter,
    #[default]
    Round,
    Bevel,
}

/// What an entry does with what those before it cover ([`fagent_vector::join`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PathOp {
    #[default]
    Union,
    Subtract,
    Intersect,
    Exclude,
}

/// The shares of its width that a stroke has where a subpath begins and where it ends, 0 to 1.
pub type Taper = [f32; 2];

/// One that changes something.
fn tapers(taper: &Taper) -> bool {
    *taper != [1.0; 2]
}

fn valid_taper(taper: &Taper) -> bool {
    taper.iter().all(|share| (0.0..=1.0).contains(share)) && *taper != [0.0; 2]
}

/// Centered on the path. Lengths are in view box units.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorStroke {
    pub color: String,
    #[serde(default = "one")]
    pub width: f32,
    #[serde(default)]
    pub cap: StrokeCap,
    #[serde(default)]
    pub join: StrokeJoin,
    /// The most widths that a miter is long, from the inner corner to its tip. Beyond that it is
    /// cut off.
    #[serde(default = "four", skip_serializing_if = "is_four")]
    pub miter_limit: f32,
    #[serde(
        default,
        deserialize_with = "dash_or_solid",
        skip_serializing_if = "Option::is_none"
    )]
    pub dash: Option<Dash>,
    /// How far into the pattern each subpath begins.
    #[serde(default, skip_serializing_if = "super::is_zero")]
    pub dash_offset: f32,
    /// Not with a `dash`. Omitted when the width stays the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taper: Option<Taper>,
}

fn one() -> f32 {
    1.0
}

/// SVG's miter limit.
fn four() -> f32 {
    MITER_LIMIT as f32
}

fn is_four(limit: &f32) -> bool {
    *limit == four()
}

impl VectorStroke {
    fn whole(&self) -> VectorStrokePatch {
        VectorStrokePatch {
            color: Some(self.color.clone()),
            width: Some(self.width),
            cap: Some(self.cap),
            join: Some(self.join),
            miter_limit: Some(self.miter_limit),
            dash: Some(self.dash),
            dash_offset: Some(self.dash_offset),
            taper: self.taper,
        }
    }
}

/// Some keys of a [`VectorStroke`], for merging over another one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VectorStrokePatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cap: Option<StrokeCap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub join: Option<StrokeJoin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub miter_limit: Option<f32>,
    /// `Some(None)`, which is `[]` or `null` in JSON, makes a dashed stroke solid.
    #[serde(
        deserialize_with = "stated_dash",
        serialize_with = "dash_or_empty",
        skip_serializing_if = "Option::is_none"
    )]
    pub dash: Option<Option<Dash>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dash_offset: Option<f32>,
    /// `[1, 1]` makes a tapered stroke even.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taper: Option<Taper>,
}

fn stated_dash<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<Dash>>, D::Error> {
    dash_or_solid(d).map(Some)
}

fn dash_or_empty<S: Serializer>(dash: &Option<Option<Dash>>, s: S) -> Result<S::Ok, S::Error> {
    let dash = dash.as_ref().and_then(Option::as_ref);
    dash.map_or(&[] as &[f32], Dash::lengths).serialize(s)
}

impl VectorStrokePatch {
    /// `under` with these keys, or a stroke of its own when it has a color. `None` paints nothing.
    pub fn over(&self, under: Option<&VectorStroke>) -> Option<VectorStroke> {
        let color = self.color.as_ref().or(under.map(|s| &s.color))?;
        let miter_limit = self.miter_limit.or(under.map(|s| s.miter_limit));
        let dash_offset = self.dash_offset.or(under.map(|s| s.dash_offset));
        let taper = self.taper.or(under.and_then(|s| s.taper));
        Some(VectorStroke {
            color: color.clone(),
            width: self.width.or(under.map(|s| s.width)).unwrap_or(1.0),
            cap: self.cap.or(under.map(|s| s.cap)).unwrap_or_default(),
            join: self.join.or(under.map(|s| s.join)).unwrap_or_default(),
            miter_limit: miter_limit.unwrap_or_else(four),
            dash: self.dash.unwrap_or(under.and_then(|s| s.dash)),
            dash_offset: dash_offset.unwrap_or(0.0),
            taper: taper.filter(tapers),
        })
    }

    fn is_valid(&self) -> bool {
        self.color.as_ref().is_none_or(|color| solid(color))
            && (self.width).is_none_or(|w| w.is_finite() && (0.0..=MAX_WIDTH).contains(&w))
            && (self.miter_limit).is_none_or(|v| (1.0..=MAX_MITER_LIMIT).contains(&v))
            && self.dash.flatten().is_none_or(|dash| dash.valid())
            && self.dash_offset.is_none_or(valid_dash_offset)
            && self.taper.as_ref().is_none_or(valid_taper)
    }
}

/// `miterLimit` is 1 up to this: beyond it corners are needles.
pub const MAX_MITER_LIMIT: f32 = 100.0;

/// The `stroke` of an entry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PartStroke {
    None(NoStroke),
    Patch(VectorStrokePatch),
}

/// `"none"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoStroke {
    None,
}

/// One entry of a path.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorPart {
    /// SVG path data, as written.
    pub d: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_rule: Option<FillRule>,
    /// A solid color or `"none"`; the node's when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    /// Over the node's, key by key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<PartStroke>,
    /// Multiplies the alpha of both paints. It makes no group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    /// One that has it makes all entries one shape ([`SceneVector::is_joined`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<PathOp>,
}

/// The authored `path`: path data, or entries painted in order, bottom first.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PathProp {
    One(String),
    Many(Vec<VectorPart>),
}

/// On scene nodes of kind `vector` and no others. The node's own `fill` is transparent and it has
/// no stroke, shadow or radius: what fills boxes, as Canvas2D does, draws nothing.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneVector {
    /// `[x, y, width, height]`, shown whole and centered in the bounds.
    pub view_box: [f32; 4],
    /// Of all parts without their own. A gradient spans the bounds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Paint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<VectorStroke>,
    /// Bottom first.
    pub parts: Vec<VectorPart>,
}

/// What fills a part.
#[derive(Clone, Copy, Debug)]
pub enum VectorFill<'a> {
    Solid(&'a str),
    /// Over the node's bounds.
    Gradient(&'a Gradient),
}

/// A part with the paint it gets from its vector: the fill, then the stroke over it.
#[derive(Clone, Debug)]
pub struct PaintedPart<'a> {
    pub d: &'a str,
    pub fill_rule: FillRule,
    pub fill: Option<VectorFill<'a>>,
    pub stroke: Option<VectorStroke>,
    /// Of both paints.
    pub opacity: f32,
}

impl SceneVector {
    /// Whether its parts are one shape, made by the `op` of each, which the vector's fills paint. Such a
    /// vector has no stroke, and its parts no paint.
    pub fn is_joined(&self) -> bool {
        self.parts.iter().any(|part| part.op.is_some())
    }

    /// The parts as they are painted, bottom first. A paint that a part leaves out is the
    /// vector's, a stroke key by key. Where neither states any there is a fill like that of text;
    /// `"none"` is a statement.
    pub fn paints(&self) -> impl Iterator<Item = PaintedPart<'_>> {
        self.parts.iter().map(|part| PaintedPart {
            d: &part.d,
            fill_rule: part.fill_rule.unwrap_or_default(),
            fill: self.fill_of(part),
            stroke: match &part.stroke {
                None => self.stroke.clone(),
                Some(PartStroke::None(_)) => None,
                Some(PartStroke::Patch(patch)) => patch.over(self.stroke.as_ref()),
            }
            .filter(|stroke| stroke.width > 0.0),
            opacity: part.opacity.unwrap_or(1.0),
        })
    }

    fn fill_of<'a>(&'a self, part: &'a VectorPart) -> Option<VectorFill<'a>> {
        let color = |color: &'a str| (color != NONE).then_some(VectorFill::Solid(color));
        match (&part.fill, &self.fill) {
            (Some(own), _) => color(own),
            (None, Some(Paint::Solid(all))) => color(all),
            (None, Some(Paint::Gradient(all))) => Some(VectorFill::Gradient(all)),
            (None, None) if self.stroke.is_none() && part.stroke.is_none() => {
                Some(VectorFill::Solid(DEFAULT_FILL))
            }
            (None, None) => None,
        }
    }

    pub fn view(&self) -> Option<ViewBox> {
        ViewBox::new(&self.view_box.map(f64::from))
    }

    /// What is wrong with it apart from the path data, whose limits are those of
    /// [`fagent_vector::scan_node`].
    pub fn check(&self) -> Result<(), &'static str> {
        const FILL: &str = "Invalid vector fill";
        const STROKE: &str = "Invalid vector stroke";
        if self.view().is_none() {
            return Err(ViewBox::RULE);
        }
        if self.is_joined() {
            let has_paint = |part: &VectorPart| {
                part.fill.is_some() || part.stroke.is_some() || part.opacity.is_some()
            };
            let first = self.parts.first().and_then(|part| part.op);
            if self.stroke.is_some()
                || self.parts.iter().any(has_paint)
                || first.unwrap_or_default() != PathOp::Union
            {
                return Err("The parts that op joins are one shape, filled by the vector alone");
            }
        }
        let named = |color: &str| solid(color) || color == "transparent" || color == NONE;
        let good = match &self.fill {
            None => true,
            Some(Paint::Solid(color)) => named(color),
            Some(gradient) => gradient.check(false).is_ok(),
        };
        if !good {
            return Err(FILL);
        }
        let resting = self.stroke.as_ref().map(VectorStroke::whole);
        if !resting.is_none_or(|stroke| stroke.is_valid()) {
            return Err(STROKE);
        }
        for part in &self.parts {
            if part.fill.as_deref().is_some_and(|color| !named(color)) {
                return Err(FILL);
            }
            if let Some(PartStroke::Patch(patch)) = &part.stroke
                && !patch.is_valid()
            {
                return Err(STROKE);
            }
            if part.opacity.is_some_and(|v| !(0.0..=1.0).contains(&v)) {
                return Err("Invalid opacity of a vector's part");
            }
        }
        let strokes = self.paints().filter_map(|part| part.stroke);
        let tapered_dash = |s: VectorStroke| s.taper.is_some() && s.dash.is_some();
        if strokes.chain(self.stroke.clone()).any(tapered_dash) {
            return Err("A tapered stroke has no dash");
        }
        Ok(())
    }
}

/// View box units, as far as coordinates may be.
const MAX_WIDTH: f32 = limits::MAX_COORDINATE as f32;

impl From<PathOp> for Op {
    fn from(op: PathOp) -> Self {
        match op {
            PathOp::Union => Self::Union,
            PathOp::Subtract => Self::Subtract,
            PathOp::Intersect => Self::Intersect,
            PathOp::Exclude => Self::Exclude,
        }
    }
}

impl From<StrokeCap> for kurbo::Cap {
    fn from(cap: StrokeCap) -> Self {
        match cap {
            StrokeCap::Butt => Self::Butt,
            StrokeCap::Round => Self::Round,
            StrokeCap::Square => Self::Square,
        }
    }
}

impl From<StrokeJoin> for kurbo::Join {
    fn from(join: StrokeJoin) -> Self {
        match join {
            StrokeJoin::Miter => Self::Miter,
            StrokeJoin::Round => Self::Round,
            StrokeJoin::Bevel => Self::Bevel,
        }
    }
}

impl From<&VectorStroke> for fagent_vector::StrokeStyle {
    fn from(stroke: &VectorStroke) -> Self {
        Self {
            width: stroke.width.into(),
            cap: stroke.cap.into(),
            join: stroke.join.into(),
            miter_limit: stroke.miter_limit.into(),
            dash: stroke.dash.and_then(|dash| dash.at(stroke.dash_offset)),
        }
    }
}
