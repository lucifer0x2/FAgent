//! Reading paints. All kinds share one record, read from a JSON value: the reader that serde derives
//! for an enum of them is built anew for every kind, format and crate, and the viewer downloads it.
use super::{
    Fill, Gradient, ImagePaint, MadePaint, MeshPoint, Paint, PaintFit, PatternOffset, Radius, Stop,
};
use crate::model::{Adjust, BlendMode, Crop};
use serde::{Deserialize, Deserializer, de::Error};
use serde_json::Value;

impl<'de> Deserialize<'de> for Paint {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let fill = read(Value::deserialize(deserializer)?).map_err(D::Error::custom)?;
        match fill.blend_mode.is_normal() {
            true => Ok(fill.paint),
            false => Err(D::Error::custom("only a paint of a list has a `blendMode`")),
        }
    }
}

/// Not generic, so that it is there once. The opacity of a color goes into its alpha.
pub(super) fn read(value: Value) -> Result<Fill, String> {
    if let Value::String(color) = value {
        return Ok(Paint::Solid(color).into());
    }
    let mut written = Written::deserialize(value).map_err(|e| e.to_string())?;
    let opacity = written.opacity.take().unwrap_or(1.0);
    if !(0.0..=1.0).contains(&opacity) {
        return Err("`opacity` is a number from 0 to 1".into());
    }
    let blend_mode = written.blend_mode.take().unwrap_or_default();
    let paint = written.paint()?.faded(opacity);
    Ok(Fill { paint, blend_mode })
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Solid,
    Linear,
    Radial,
    Conic,
    Diamond,
    Image,
    Noise,
    Pattern,
    Mesh,
}

/// The keys of every kind; each takes its own and leaves none.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Written {
    #[serde(rename = "type")]
    kind: Kind,
    angle: Option<f32>,
    from: Option<[f32; 2]>,
    to: Option<[f32; 2]>,
    center: Option<[f32; 2]>,
    radius: Option<Radius>,
    stops: Option<Vec<Stop>>,
    asset_id: Option<String>,
    fit: Option<PaintFit>,
    crop: Option<Crop>,
    scale: Option<f32>,
    adjust: Option<Adjust>,
    color: Option<String>,
    opacity: Option<f32>,
    blend_mode: Option<BlendMode>,
    size: Option<f32>,
    density: Option<f32>,
    colors: Option<Vec<String>>,
    seed: Option<u32>,
    node_id: Option<String>,
    gap: Option<f32>,
    offset: Option<PatternOffset>,
    points: Option<Vec<MeshPoint>>,
}

impl Written {
    fn paint(mut self) -> Result<Paint, String> {
        const MIDDLE: [f32; 2] = [0.5, 0.5];
        let paint = match self.kind {
            Kind::Solid => Paint::Solid(self.color.take().ok_or("missing field `color`")?),
            Kind::Image => Paint::Image(ImagePaint {
                kind: Default::default(),
                asset_id: self.asset_id.take().ok_or("missing field `assetId`")?,
                fit: self.fit.take().unwrap_or_default(),
                crop: self.crop.take(),
                scale: self.scale.take().unwrap_or(1.0),
                opacity: 1.0,
                adjust: (self.adjust.take())
                    .filter(|adjust| !adjust.is_nothing())
                    .map(Box::new),
            }),
            Kind::Noise => Paint::Made(MadePaint::Noise {
                size: self.size.take().unwrap_or(1.0),
                density: self.density.take().unwrap_or(0.5),
                colors: (self.colors.take()).unwrap_or_else(|| vec!["#000000".into()]),
                seed: self.seed.take().unwrap_or(0),
            }),
            Kind::Pattern => Paint::Made(MadePaint::Pattern {
                node_id: self.node_id.take().ok_or("missing field `nodeId`")?,
                scale: self.scale.take().unwrap_or(1.0),
                gap: self.gap.take().unwrap_or(0.0),
                offset: self.offset.take(),
                opacity: 1.0,
            }),
            Kind::Mesh => Paint::Made(MadePaint::Mesh {
                points: self.points.take().ok_or("missing field `points`")?,
            }),
            kind => {
                let stops = self.stops.take().ok_or("missing field `stops`")?;
                let angle = self.angle.take();
                Paint::Gradient(match kind {
                    Kind::Linear => Gradient::Linear {
                        angle: angle.unwrap_or(180.0),
                        from: self.from.take(),
                        to: self.to.take(),
                        stops,
                    },
                    Kind::Conic => Gradient::Conic {
                        angle: angle.unwrap_or(0.0),
                        center: self.center.take().unwrap_or(MIDDLE),
                        stops,
                    },
                    Kind::Radial => Gradient::Radial {
                        center: self.center.take().unwrap_or(MIDDLE),
                        radius: self.radius.take(),
                        angle: angle.unwrap_or(0.0),
                        stops,
                    },
                    _ => Gradient::Diamond {
                        center: self.center.take().unwrap_or(MIDDLE),
                        radius: self.radius.take(),
                        angle: angle.unwrap_or(0.0),
                        stops,
                    },
                })
            }
        };
        match self.is_empty() {
            true => Ok(paint),
            false => Err(format!("a key that no {:?} paint takes", self.kind)),
        }
    }

    fn is_empty(&self) -> bool {
        self.angle.is_none()
            && self.from.is_none()
            && self.to.is_none()
            && self.center.is_none()
            && self.radius.is_none()
            && self.stops.is_none()
            && self.asset_id.is_none()
            && self.fit.is_none()
            && self.crop.is_none()
            && self.scale.is_none()
            && self.adjust.is_none()
            && self.color.is_none()
            && self.size.is_none()
            && self.density.is_none()
            && self.colors.is_none()
            && self.seed.is_none()
            && self.node_id.is_none()
            && self.gap.is_none()
            && self.offset.is_none()
            && self.points.is_none()
    }
}
