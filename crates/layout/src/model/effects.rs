//! What is done to a layer, or to what is behind it, once it is painted. Each kind of effect is a
//! variant here and a row of `fagent_scene_input`'s table; a node has at most one of each.
use super::SceneNode;
use serde::{Deserialize, Deserializer, Serialize};

/// Largest radius of a blur, px.
pub const MAX_BLUR: f32 = 250.0;

/// Backdrop effects that one root frame draws. The nodes after them are painted without theirs.
pub const MAX_BACKDROPS: usize = 32;

/// A radius is the standard deviation, as in CSS `blur()`; Figma shows twice that.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Effect {
    /// Of the layer with everything in it.
    Blur { radius: f32 },
    /// Of what is behind a box, seen through it.
    BackdropBlur { radius: f32 },
}

/// An effect as it is written: one record with the keys of every kind. A derived reader of the enum
/// is several times as large in the viewer's engine.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    #[serde(rename = "type")]
    kind: Kind,
    radius: f32,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Blur,
    BackdropBlur,
}

impl<'de> Deserialize<'de> for Effect {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let Written { kind, radius } = Written::deserialize(from)?;
        Ok(match kind {
            Kind::Blur => Self::Blur { radius },
            Kind::BackdropBlur => Self::BackdropBlur { radius },
        })
    }
}

impl Effect {
    /// Whether it is within the limits.
    pub fn valid(&self) -> bool {
        match self {
            Self::Blur { radius } | Self::BackdropBlur { radius } => {
                radius.is_finite() && (0.0..=MAX_BLUR).contains(radius)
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
            Self::Blur { radius } | Self::BackdropBlur { radius } => *radius > 0.0,
        }
    }
}

/// Those of `effects` that change anything: what a scene node has of them.
pub fn shown_effects(effects: &[Effect]) -> Vec<Effect> {
    effects.iter().copied().filter(Effect::shows).collect()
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

    /// The effect on the node itself, if it has one.
    pub fn layer_effect(&self) -> Option<&Effect> {
        self.effects.iter().find(|effect| !effect.is_backdrop())
    }
}

/// The nodes of one frame, in scene order, whose backdrop effect is beyond [`MAX_BACKDROPS`].
pub fn backdrops_beyond_limit(nodes: &[SceneNode]) -> impl Iterator<Item = &SceneNode> {
    let with = nodes.iter().filter(|n| !n.hidden && n.backdrop().is_some());
    with.skip(MAX_BACKDROPS)
}
