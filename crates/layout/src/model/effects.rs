//! What is done to a layer, or to what is behind it, once it is painted. Each kind of effect is a
//! variant here and a row of `fagent_scene_input`'s table; a node has at most one of each.
use super::SceneNode;
use super::paint::{GRAIN, solid};
use serde::{Deserialize, Deserializer, Serialize};

/// Largest radius of a blur, px.
pub const MAX_BLUR: f32 = 250.0;

/// Furthest that a texture moves anything, px.
pub const MAX_ROUGHNESS: f32 = 50.0;

/// Most colors of a dither.
pub const MAX_DITHER_COLORS: usize = 8;

/// Backdrop effects that one root frame draws. The nodes after them are painted without theirs.
pub const MAX_BACKDROPS: usize = 32;

/// A radius of a blur is the standard deviation, as in CSS `blur()`; Figma shows twice that.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Effect {
    /// Of the layer with everything in it.
    Blur { radius: f32 },
    /// Of what is behind a box, seen through it.
    BackdropBlur { radius: f32 },
    /// The layer with every point moved by up to `radius` px, as noise with bumps of `size` px says.
    Texture { size: f32, radius: f32 },
    /// The layer as dots, `size` px apart: the darker, the larger.
    Halftone {
        size: f32,
        /// Of the dots, and of what is between them. Without: their own color, and nothing.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        colors: Vec<String>,
    },
    /// The layer in few colors, mixed from squares of `size` px.
    Dither {
        size: f32,
        /// From dark to light. Without: each channel is 0 or full.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        colors: Vec<String>,
    },
}

/// An effect as it is written: one record with the keys of every kind. A derived reader of the enum
/// is several times as large in the viewer's engine.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    #[serde(rename = "type")]
    kind: Kind,
    radius: Option<f32>,
    size: Option<f32>,
    colors: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Blur,
    BackdropBlur,
    Texture,
    Halftone,
    Dither,
}

impl<'de> Deserialize<'de> for Effect {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let mut written = Written::deserialize(from)?;
        let effect = written.effect();
        effect.map_err(<D::Error as serde::de::Error>::custom)
    }
}

impl Written {
    fn effect(&mut self) -> Result<Effect, &'static str> {
        const RADIUS: &str = "missing field `radius`";
        const SIZE: &str = "missing field `size`";
        let (radius, size) = (self.radius.take(), self.size.take());
        let colors = self.colors.take();
        let few = |colors: Option<Vec<String>>| colors.unwrap_or_default();
        match (self.kind, radius, size, colors) {
            (Kind::Blur, Some(radius), None, None) => Ok(Effect::Blur { radius }),
            (Kind::BackdropBlur, Some(radius), None, None) => Ok(Effect::BackdropBlur { radius }),
            (Kind::Texture, Some(radius), Some(size), None) => Ok(Effect::Texture { size, radius }),
            (Kind::Halftone, None, Some(size), colors) => Ok(Effect::Halftone {
                size,
                colors: few(colors),
            }),
            (Kind::Dither, None, Some(size), colors) => Ok(Effect::Dither {
                size,
                colors: few(colors),
            }),
            (Kind::Blur | Kind::BackdropBlur | Kind::Texture, None, ..) => Err(RADIUS),
            (Kind::Texture | Kind::Halftone | Kind::Dither, _, None, _) => Err(SIZE),
            _ => Err("a key that no such effect takes"),
        }
    }
}

impl Effect {
    /// Whether it is within the limits.
    pub fn valid(&self) -> bool {
        let colored = |colors: &[String], most: usize| {
            colors.len() <= most && colors.iter().all(|color| solid(color))
        };
        match self {
            Self::Blur { radius } | Self::BackdropBlur { radius } => {
                (0.0..=MAX_BLUR).contains(radius)
            }
            Self::Texture { size, radius } => {
                GRAIN.contains(size) && (0.0..=MAX_ROUGHNESS).contains(radius)
            }
            Self::Halftone { size, colors } => GRAIN.contains(size) && colored(colors, 2),
            Self::Dither { size, colors } => {
                GRAIN.contains(size) && colors.len() != 1 && colored(colors, MAX_DITHER_COLORS)
            }
        }
    }

    /// Whether it is about what is behind the node: only a box has a shape to see that through.
    pub fn is_backdrop(&self) -> bool {
        matches!(self, Self::BackdropBlur { .. })
    }

    /// Whether it changes anything.
    pub fn shows(&self) -> bool {
        match self {
            Self::Blur { radius }
            | Self::BackdropBlur { radius }
            | Self::Texture { radius, .. } => *radius > 0.0,
            Self::Halftone { .. } | Self::Dither { .. } => true,
        }
    }
}

/// Those of `effects` that change anything: what a scene node has of them.
pub fn shown_effects(effects: &[Effect]) -> Vec<Effect> {
    effects.iter().filter(|e| e.shows()).cloned().collect()
}

/// Whether a node of `kind` may have `effects`: each within its limits, none twice, and a backdrop
/// only for a box.
pub fn valid_effects(effects: &[Effect], kind: &str) -> bool {
    let once = |(i, effect): (usize, &Effect)| {
        let of_kind =
            |other: &Effect| std::mem::discriminant(other) == std::mem::discriminant(effect);
        !effects[..i].iter().any(of_kind)
    };
    let fits = |effect: &Effect| {
        effect.valid() && !(matches!(kind, "text" | "vector") && effect.is_backdrop())
    };
    effects.iter().all(fits) && effects.iter().enumerate().all(once)
}

impl SceneNode {
    /// The effect on what is behind the node, if it has one.
    pub fn backdrop(&self) -> Option<&Effect> {
        self.effects.iter().find(|effect| effect.is_backdrop())
    }

    /// The effects on the node itself, in the order in which they are applied: that of the list.
    pub fn layer_effects(&self) -> impl Iterator<Item = &Effect> {
        self.effects.iter().filter(|effect| !effect.is_backdrop())
    }

    /// The first of them, if there is one.
    pub fn layer_effect(&self) -> Option<&Effect> {
        self.layer_effects().next()
    }
}

/// The nodes of one frame, in scene order, whose backdrop effect is beyond [`MAX_BACKDROPS`].
pub fn backdrops_beyond_limit(nodes: &[SceneNode]) -> impl Iterator<Item = &SceneNode> {
    let with = nodes.iter().filter(|n| !n.hidden && n.backdrop().is_some());
    with.skip(MAX_BACKDROPS)
}
