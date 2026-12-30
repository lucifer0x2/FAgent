//! What is done to a layer, or to what is behind it, once it is painted. Each kind of effect is a
//! variant here and a row of `fagent_scene_input`'s table; a node has at most one of each.
use super::SceneNode;
use super::paint::{GRAIN, solid};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashSet;

/// Largest radius of a blur, px.
pub const MAX_BLUR: f32 = 250.0;

/// Widest edge of a glass, px.
pub const MAX_DEPTH: f32 = 200.0;

/// Furthest that a texture moves anything, px.
pub const MAX_ROUGHNESS: f32 = 50.0;

/// Most colors of a dither.
pub const MAX_DITHER_COLORS: usize = 8;

/// Angles, degrees.
const TURN: std::ops::RangeInclusive<f32> = -360.0..=360.0;

/// Backdrop effects that one root frame draws. The nodes after them are painted without theirs.
pub const MAX_BACKDROPS: usize = 32;

/// A radius of a blur is the standard deviation, as in CSS `blur()`; Figma shows twice that.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum Effect {
    /// Of the layer with everything in it.
    Blur { radius: f32 },
    /// Of what is behind a box, seen through it.
    BackdropBlur { radius: f32 },
    /// The same two with a radius that changes from one side of the box to the other, along `angle`
    /// as that of a gradient.
    #[serde(rename = "blur")]
    GrowingBlur { radius: [f32; 2], angle: f32 },
    #[serde(rename = "backdrop-blur")]
    GrowingBackdropBlur { radius: [f32; 2], angle: f32 },
    /// What is behind a box, seen through a pane of glass with a round edge.
    Glass(Glass),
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

/// How a glass looks. What is not written has its value from [`Glass::default`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Glass {
    /// Of the blur of what is behind it.
    pub radius: f32,
    /// How much the edge bends that, 0 to 1.
    pub refraction: f32,
    /// How far the edge reaches into the box, px.
    pub depth: f32,
    /// How much further it bends blue than red, 0 to 1.
    pub dispersion: f32,
    /// Of the light on the edge, 0 to 1.
    pub light_intensity: f32,
    /// Where that comes from, degrees clockwise from the top.
    pub light_angle: f32,
    /// How far the light spreads, along the edge and into the box, 0 to 1.
    pub splay: f32,
}

impl Default for Glass {
    /// What `{"type":"glass"}` is.
    fn default() -> Self {
        Self {
            radius: 3.0,
            refraction: 0.8,
            depth: 20.0,
            dispersion: 0.3,
            light_intensity: 0.8,
            light_angle: -45.0,
            splay: 0.2,
        }
    }
}

impl Glass {
    fn valid(&self) -> bool {
        let share = |v: f32| (0.0..=1.0).contains(&v);
        (0.0..=MAX_BLUR).contains(&self.radius)
            && (0.0..=MAX_DEPTH).contains(&self.depth)
            && [self.refraction, self.dispersion].into_iter().all(share)
            && [self.light_intensity, self.splay].into_iter().all(share)
            && TURN.contains(&self.light_angle)
    }

    /// Whether it bends anything.
    pub fn bends(&self) -> bool {
        self.refraction > 0.0 && self.depth > 0.0
    }
}

/// An effect as it is written: one record with the keys of every kind. A derived reader of the enum
/// is several times as large in the viewer's engine.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Written {
    #[serde(rename = "type")]
    kind: Kind,
    radius: Option<Radius>,
    size: Option<f32>,
    colors: Option<Vec<String>>,
    angle: Option<f32>,
    refraction: Option<f32>,
    depth: Option<f32>,
    dispersion: Option<f32>,
    light_intensity: Option<f32>,
    light_angle: Option<f32>,
    splay: Option<f32>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(untagged)]
enum Radius {
    Even(f32),
    Growing([f32; 2]),
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Blur,
    BackdropBlur,
    Glass,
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

/// Of a blur that grows without one: down.
const DOWN: f32 = 180.0;

impl Written {
    fn effect(&mut self) -> Result<Effect, &'static str> {
        const RADIUS: &str = "missing field `radius`";
        const SIZE: &str = "missing field `size`";
        const OTHER: &str = "a key that no such effect takes";
        let (radius, size) = (self.radius.take(), self.size.take());
        let (colors, angle) = (self.colors.take(), self.angle.take());
        let few = |colors: Option<Vec<String>>| colors.unwrap_or_default();
        let glass = [
            self.refraction,
            self.depth,
            self.dispersion,
            self.light_intensity,
            self.light_angle,
            self.splay,
        ];
        if matches!(self.kind, Kind::Glass) {
            return match (radius, size, colors, angle) {
                (None | Some(Radius::Even(_)), None, None, None) => Ok(self.glass(radius)),
                _ => Err(OTHER),
            };
        }
        if glass.iter().any(Option::is_some) {
            return Err(OTHER);
        }
        // As much at both ends is no other blur than one that has no ends.
        let radius = match radius {
            Some(Radius::Growing([start, end])) if start == end => Some(Radius::Even(start)),
            _ => radius,
        };
        match (self.kind, radius, size, colors) {
            (Kind::Blur, Some(Radius::Growing(radius)), None, None) => {
                let angle = angle.unwrap_or(DOWN);
                Ok(Effect::GrowingBlur { radius, angle })
            }
            (Kind::BackdropBlur, Some(Radius::Growing(radius)), None, None) => {
                let angle = angle.unwrap_or(DOWN);
                Ok(Effect::GrowingBackdropBlur { radius, angle })
            }
            (Kind::Blur, Some(Radius::Even(radius)), None, None) => Ok(Effect::Blur { radius }),
            (Kind::BackdropBlur, Some(Radius::Even(radius)), None, None) => {
                Ok(Effect::BackdropBlur { radius })
            }
            _ if angle.is_some() => Err(OTHER),
            (Kind::Texture, Some(Radius::Even(radius)), Some(size), None) => {
                Ok(Effect::Texture { size, radius })
            }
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
            _ => Err(OTHER),
        }
    }

    fn glass(&self, radius: Option<Radius>) -> Effect {
        let own = Glass::default();
        Effect::Glass(Glass {
            radius: match radius {
                Some(Radius::Even(radius)) => radius,
                _ => own.radius,
            },
            refraction: self.refraction.unwrap_or(own.refraction),
            depth: self.depth.unwrap_or(own.depth),
            dispersion: self.dispersion.unwrap_or(own.dispersion),
            light_intensity: self.light_intensity.unwrap_or(own.light_intensity),
            light_angle: self.light_angle.unwrap_or(own.light_angle),
            splay: self.splay.unwrap_or(own.splay),
        })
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
            Self::GrowingBlur { radius, angle } | Self::GrowingBackdropBlur { radius, angle } => {
                radius.iter().all(|end| (0.0..=MAX_BLUR).contains(end)) && TURN.contains(angle)
            }
            Self::Glass(glass) => glass.valid(),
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
        matches!(
            self,
            Self::BackdropBlur { .. } | Self::GrowingBackdropBlur { .. } | Self::Glass(_)
        )
    }

    /// Whether a node cannot have both: they are of one type, or both about what is behind it.
    fn excludes(&self, other: &Self) -> bool {
        use std::mem::discriminant;
        let is_blur =
            |effect: &Self| matches!(effect, Self::Blur { .. } | Self::GrowingBlur { .. });
        discriminant(self) == discriminant(other)
            || (self.is_backdrop() && other.is_backdrop())
            || (is_blur(self) && is_blur(other))
    }

    /// Whether it changes anything.
    pub fn shows(&self) -> bool {
        match self {
            Self::Blur { radius }
            | Self::BackdropBlur { radius }
            | Self::Texture { radius, .. } => *radius > 0.0,
            // Their ends are not the same.
            Self::GrowingBlur { .. } | Self::GrowingBackdropBlur { .. } => true,
            Self::Glass(glass) => {
                glass.radius > 0.0 || glass.light_intensity > 0.0 || glass.bends()
            }
            Self::Halftone { .. } | Self::Dither { .. } => true,
        }
    }
}

/// Those of `effects` that change anything: what a scene node has of them.
pub fn shown_effects(effects: &[Effect]) -> Vec<Effect> {
    effects.iter().filter(|e| e.shows()).cloned().collect()
}

/// Whether a node of `kind` may have `effects`: each within its limits, none twice, and one backdrop,
/// only for a box.
pub fn valid_effects(effects: &[Effect], kind: &str) -> bool {
    let once =
        |(i, effect): (usize, &Effect)| !effects[..i].iter().any(|other| other.excludes(effect));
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

/// The nodes of one frame, in scene order, whose backdrop effect is beyond [`MAX_BACKDROPS`]. Those that are not
/// seen, as they or something around them has `opacity` 0, are not counted.
pub fn backdrops_beyond_limit(nodes: &[SceneNode]) -> impl Iterator<Item = &SceneNode> {
    let mut faded = HashSet::new();
    let with = nodes.iter().filter(move |n| {
        // Parents come before what is in them.
        let within = n.parent_id.as_deref();
        if n.hidden || n.opacity <= 0.0 || within.is_some_and(|id| faded.contains(id)) {
            faded.insert(n.id.as_str());
            return false;
        }
        n.backdrop().is_some()
    });
    with.skip(MAX_BACKDROPS)
}
