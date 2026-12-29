//! Reading paints. All kinds share one record, read from a JSON value: the reader that serde derives
//! for an enum of them is built anew for every kind, format and crate, and the viewer downloads it.
use super::{Gradient, ImagePaint, Paint, PaintFit, Radius, Stop};
use crate::model::Crop;
use serde::{Deserialize, Deserializer, de::Error};
use serde_json::Value;

impl<'de> Deserialize<'de> for Paint {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        read(Value::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}

/// Not generic, so that it is there once.
fn read(value: Value) -> Result<Paint, String> {
    match value {
        Value::String(color) => Ok(Paint::Solid(color)),
        value => Written::deserialize(value)
            .map_err(|e| e.to_string())?
            .paint(),
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Linear,
    Radial,
    Conic,
    Diamond,
    Image,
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
}

impl Written {
    fn paint(mut self) -> Result<Paint, String> {
        const MIDDLE: [f32; 2] = [0.5, 0.5];
        let paint = match self.kind {
            Kind::Image => Paint::Image(ImagePaint {
                kind: Default::default(),
                asset_id: self.asset_id.take().ok_or("missing field `assetId`")?,
                fit: self.fit.take().unwrap_or_default(),
                crop: self.crop.take(),
                scale: self.scale.take().unwrap_or(1.0),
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
                    Kind::Diamond | Kind::Image => Gradient::Diamond {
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
    }
}
