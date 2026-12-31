use serde::{Deserialize, Serialize};
use std::borrow::Cow;
mod adjust;
mod blend;
mod dash;
mod decoration;
mod effects;
mod layout;
mod mask;
mod paint;
mod shadow;
mod stroke;
mod text;
mod text_path;
mod turn;
mod vector;
pub use adjust::{Adjust, Curves, STEPS as ADJUST_STEPS, image_key, image_of};
pub use blend::BlendMode;
pub use dash::{Dash, MAX_DASH_OFFSET, valid_dash_offset};
pub use decoration::{
    DecorationLook, DecorationStyle, InkBand, MAX_DECORATION, SceneDecoration, TextDecoration, Wave,
};
pub use effects::{
    Effect, Glass, MAX_BACKDROPS, MAX_BLUR, MAX_DEPTH, MAX_DITHER_COLORS, MAX_ROUGHNESS,
    backdrops_beyond_limit, shown_effects, valid_effects,
};
pub use layout::{Layout, LayoutBreakpoint, LayoutRule, Padding, Sizing, Stack};
pub use mask::{IsMask, MaskKind, luminance};
pub use paint::{
    Fill, Fills, GRAIN, Gradient, ImagePaint, MAX_FILLS, MAX_GAP, MAX_MESH_POINTS,
    MAX_NOISE_COLORS, MadePaint, MeshPoint, Paint, PaintFit, PatternOffset, Radius, Run, Stop,
};
pub use shadow::{MAX_TEXT_SHADOWS, Shadow};
pub use stroke::{
    MAX_STROKES, SceneStroke, Sides, StrokeColor, StrokeInput, StrokeProp, TextStroke,
};
pub use text::{
    MAX_AXES, MAX_FEATURE_VALUE, MAX_FEATURES, MeasureCache, MeasureRequest, Measurement, OWN_AXES,
    Tags, TextLine, valid_tag,
};
pub use text_path::{TextPath, TextPathInput};
pub use turn::{
    Flip, MAX_COPIED_NODES, MAX_REPEATS, MAX_STEP, MAX_TURN, Repeat, RepeatProp, copied_nodes,
    is_whole_turn, turned,
};
pub use vector::{
    FillRule, MAX_MITER_LIMIT, NoStroke, PaintedPart, PartStroke, PathOp, PathProp, SceneVector,
    StrokeCap, StrokeJoin, Taper, VectorFill, VectorPart, VectorStroke, VectorStrokePatch,
};

/// Path data that a text runs along: a read shows it whole, unlike that of a vector.
pub const MAX_TEXT_PATH_BYTES: usize = 2048;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Viewport {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Font {
    pub id: String,
    pub family: String,
    pub hash: String,
    pub url: String,
    #[serde(default = "weight")]
    pub weight: u16,
    #[serde(default = "normal")]
    pub style: String,
}
fn weight() -> u16 {
    400
}
fn normal() -> String {
    "normal".into()
}
fn default_theme() -> String {
    "default".into()
}
fn is_zero(v: &f32) -> bool {
    *v == 0.0
}
fn none_or_zero(v: &Option<f32>) -> bool {
    v.is_none_or(|v| v == 0.0)
}
fn no_tags<T>(tags: &Option<impl std::borrow::Borrow<Tags<T>>>) -> bool {
    tags.as_ref().is_none_or(|tags| tags.borrow().is_empty())
}
fn no_adjust(v: &Option<Adjust>) -> bool {
    v.is_none_or(|v| v.is_nothing())
}
fn none_or_normal(v: &Option<BlendMode>) -> bool {
    v.is_none_or(|v| v.is_normal())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub id: String,
    pub hash: String,
    pub url: String,
    pub media_type: String,
}

/// Normalized source-image rectangle, before contain/cover/fill.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Crop {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Props {
    pub effective_theme: Option<String>,
    pub name: Option<String>,
    pub width: Option<Sizing>,
    pub height: Option<Sizing>,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub min_width: Option<f32>,
    pub max_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
    pub layout: Option<Layout>,
    pub text: Option<String>,
    pub font_id: Option<String>,
    pub font_size: Option<f32>,
    pub line_height: Option<f32>,
    pub text_wrap: Option<String>,
    pub letter_spacing: Option<f32>,
    pub text_align: Option<String>,
    pub text_decoration: Option<TextDecoration>,
    pub text_transform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_lines: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_overflow: Option<String>,
    #[serde(default, skip_serializing_if = "no_tags")]
    pub font_features: Option<Tags<u16>>,
    #[serde(default, skip_serializing_if = "no_tags")]
    pub font_variations: Option<Tags<f32>>,
    pub fill: Option<Fills>,
    pub asset_id: Option<String>,
    pub fit: Option<String>,
    /// With every slider at 0 it is as good as none, also for the scene's key.
    #[serde(default, skip_serializing_if = "no_adjust")]
    pub adjust: Option<Adjust>,
    pub opacity: Option<f32>,
    pub clip: Option<bool>,
    pub radius: Option<Sides<f32>>,
    /// 0..1, for boxes. 0 is as good as none, also for the scene's key.
    #[serde(default, skip_serializing_if = "none_or_zero")]
    pub corner_smoothing: Option<f32>,
    pub shadow: Option<Vec<Shadow>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<Vec<Effect>>,
    /// `normal` is as good as none, also for the scene's key.
    #[serde(default, skip_serializing_if = "none_or_normal")]
    pub blend_mode: Option<BlendMode>,
    /// `"none"` is as good as none, also for the scene's key.
    #[serde(default, skip_serializing_if = "mask::no_mask")]
    pub mask: Option<Paint>,
    #[serde(default, skip_serializing_if = "IsMask::is_none")]
    pub is_mask: Option<IsMask>,
    /// Degrees clockwise. 0 is as good as none, and so are the others of a node that is as it was, also
    /// for the scene's key.
    #[serde(default, skip_serializing_if = "none_or_zero")]
    pub rotate: Option<f32>,
    #[serde(default, skip_serializing_if = "turn::no_flip")]
    pub flip: Option<Flip>,
    #[serde(default, skip_serializing_if = "RepeatProp::is_none")]
    pub repeat: Option<RepeatProp>,
    pub crop: Option<Crop>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<StrokeProp>,
    /// `false` takes the node out of layout (`Display::None`) unless it is the scene root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathProp>,
    /// `[width, height]` or `[x, y, width, height]`; 24×24 when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_box: Option<Vec<f32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_rule: Option<FillRule>,
    /// Of texts, in a box that does not hug them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_path: Option<TextPathInput>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthoredNode {
    pub id: String,
    pub parent_id: Option<String>,
    pub kind: String,
    #[serde(default)]
    pub props: Props,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutInput {
    pub schema_version: u32,
    pub project_id: String,
    pub revision: u64,
    pub frame_id: String,
    pub viewport: Viewport,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_theme")]
    pub state: String,
    pub nodes: Vec<AuthoredNode>,
    #[serde(default)]
    pub fonts: Vec<Font>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneNode {
    pub id: String,
    #[serde(default = "default_theme")]
    pub effective_theme: String,
    pub parent_id: Option<String>,
    pub kind: String,
    pub bounds: Bounds,
    pub lines: Vec<TextLine>,
    pub font_id: Option<String>,
    pub font_size: f32,
    pub line_height: f32,
    #[serde(default)]
    pub letter_spacing: f32,
    /// This and `fontVariations`: Vello, SVG and the HTML preview only. Omitted when empty.
    /// Boxed like the decoration: few texts have them, and walks over a scene pay for its size.
    #[serde(default, skip_serializing_if = "no_tags")]
    pub font_features: Option<Box<Tags<u16>>>,
    #[serde(default, skip_serializing_if = "no_tags")]
    pub font_variations: Option<Box<Tags<f32>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decoration: Option<Box<SceneDecoration>>,
    pub fill: Paint,
    /// Fills painted over `fill`, in order (Vello, SVG and the HTML preview; Canvas2D draws `fill`
    /// alone). Omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_fills: Vec<Fill>,
    pub asset_id: Option<String>,
    pub fit: String,
    /// What is done to the pixels of an image node (Vello, SVG and the HTML preview). Omitted when nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adjust: Option<Box<Adjust>>,
    pub opacity: f32,
    pub clip: bool,
    /// The author set `clip: true` (not the frame default). Diagnostics only: painting reads `clip`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clip_authored: bool,
    pub radius: Sides<f32>,
    /// 0..1: how much of each corner's arc gives way to curves that ease into the edges (Vello, SVG
    /// and the HTML preview only; the others draw round corners). Omitted when 0 and where
    /// no corner has a radius.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub corner_smoothing: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shadow: Vec<Shadow>,
    /// Effects on the node and on what is behind it, as authored (Vello and the HTML preview; SVG
    /// blurs and textures of the layer). Omitted when none shows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    /// How the node, as one picture, is put on what its group has painted before it (Vello, SVG and the
    /// HTML preview). Omitted when normal and on the root: there is nothing behind that.
    #[serde(default, skip_serializing_if = "BlendMode::is_normal")]
    pub blend_mode: BlendMode,
    /// The node with everything in it is seen through the alpha of this paint, in its box with the corners
    /// that has, and not at all beside that (Vello, SVG and the HTML preview).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<Box<Paint>>,
    /// The node is not drawn: its later siblings, up to the next mask, are one group seen through it
    /// (Vello, SVG and the HTML preview). Omitted on the root, which has no siblings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_mask: Option<MaskKind>,
    /// Degrees clockwise about the middle of the box, paint only: `bounds`, here and in everything below,
    /// are those of the upright node ([`SceneNode::turn`]; Vello, SVG and the HTML preview). Omitted when 0
    /// and on the root, which is never turned.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rotate: f32,
    /// Before that it is mirrored. Omitted like `rotate`.
    #[serde(default, skip_serializing_if = "Flip::is_none")]
    pub flip: Flip,
    /// The node with everything in it is painted several times, under its `rotate`, `mask`, effects and
    /// opacity (Vello, SVG and the HTML preview). Omitted when once and on the root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Box<Repeat>>,
    pub crop: Option<Crop>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<SceneStroke>,
    /// Strokes painted over `stroke`, in order (Vello and the HTML preview only; other
    /// renderers draw `stroke` alone). Never set without `stroke`; omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_strokes: Vec<SceneStroke>,
    /// `stroke` of a text (Vello, SVG and the HTML preview; the Canvas2D painter leaves it out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_stroke: Option<Box<TextStroke>>,
    /// `shadow` of a text, first on top (Vello and the HTML preview). `shadow` itself is that of a
    /// box to every renderer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text_shadow: Vec<Shadow>,
    /// The way of the one line of a text (Vello, SVG and the HTML preview; the Canvas2D painter draws it
    /// straight).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_path: Option<Box<TextPath>>,
    /// `visible:false` here or on an ancestor below the scene root: zero bounds at the
    /// parent origin, no lines, never painted or hit. Omitted when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// On nodes of kind `vector`, and only there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vector: Option<Box<SceneVector>>,
}
impl SceneNode {
    /// Every fill, bottom first: `fill`, then `extraFills`.
    pub fn fills(&self) -> impl Iterator<Item = (&Paint, BlendMode)> {
        let bottom = (&self.fill, BlendMode::Normal);
        std::iter::once(bottom).chain(self.extra_fills.iter().map(Fill::as_ref))
    }
    /// That of an image node itself, by its [`image_key`].
    pub fn image(&self) -> Option<Cow<'_, str>> {
        let asset = self.asset_id.as_deref().filter(|_| self.kind == "image")?;
        Some(image_key(asset, self.adjust.as_deref()))
    }
    /// The [`image_key`]s of all images it is painted with, its own included.
    pub fn images(&self) -> impl Iterator<Item = Cow<'_, str>> {
        let paints = self.paints().filter_map(|paint| match paint {
            Paint::Image(image) => Some(image.key()),
            _ => None,
        });
        self.image().into_iter().chain(paints)
    }
    /// Everything it is painted with: its fills, the paints of its vector, strokes and outline, and its
    /// `mask`.
    pub fn paints(&self) -> impl Iterator<Item = &Paint> {
        let vector = self.vector.iter().flat_map(|vector| vector.fills());
        let fills = self.fills().chain(vector).map(|(paint, _)| paint);
        let lines = self
            .vector
            .iter()
            .filter_map(|vector| vector.stroke.as_ref());
        let lines = lines.map(|stroke| &stroke.color);
        let strokes = self.strokes().filter_map(|stroke| stroke.paint.as_deref());
        let outline = self.text_stroke.iter().map(|stroke| &stroke.paint);
        let own = fills.chain(lines).chain(strokes).chain(outline);
        own.chain(self.mask.as_deref())
    }
    /// The assets whose images it paints with; that of an image node itself is `asset_id`.
    pub fn paint_assets(&self) -> impl Iterator<Item = &str> {
        self.paints().filter_map(Paint::asset_id)
    }
    /// The shadows that follow what a text or a vector paints, first on top. `shadow` has those of
    /// boxes.
    pub fn cast_shadows(&self) -> &[Shadow] {
        let of_vector = self.vector.as_deref().map(|vector| &vector.shadow);
        of_vector.unwrap_or(&self.text_shadow)
    }
    /// Every painted stroke, bottom first: `stroke`, then `extraStrokes`.
    pub fn strokes(&self) -> impl Iterator<Item = &SceneStroke> {
        self.stroke.iter().chain(&self.extra_strokes)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Provenance {
    pub project_id: String,
    pub revision: u64,
    pub frame_id: String,
    pub viewport: Viewport,
    pub theme: String,
    pub state: String,
    pub scene_version: String,
    pub renderer_version: String,
    pub source_scene_key: String,
    pub font_manifest_hash: String,
    pub asset_manifest_hash: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    pub schema_version: u32,
    pub coordinate_space: String,
    pub provenance: Provenance,
    pub nodes: Vec<SceneNode>,
    pub fonts: Vec<Font>,
    pub assets: Vec<Asset>,
    pub diagnostics: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
#[expect(
    clippy::large_enum_variant,
    reason = "Preserve the existing public LayoutStep::Ready { scene: Scene } API; boxing is an unrelated breaking change"
)]
pub enum LayoutStep {
    Pending { requests: Vec<MeasureRequest> },
    Ready { scene: Scene },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LayoutError {
    pub code: String,
    pub message: String,
}
impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for LayoutError {}
