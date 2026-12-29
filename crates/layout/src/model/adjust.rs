//! `adjust` of an image: seven sliders, -1..1, applied to its pixels as they are stored.
//!
//! # The formulas
//!
//! They are here and nowhere else in Rust; `web/src/preview/adjust.ts` has them for CSS, and a test holds
//! both to `fixtures/adjust.json`. A value `v` is a channel of straight sRGB, 0..1, not linear light.
//! First a curve for each channel:
//!
//! ```text
//! v = v × 2^exposure                                          twice or half as bright
//! v = v × 2^(0.3 temperature + 0.1 tint)      for red         amber to the right, magenta too
//!     v × 2^(-0.2 tint)                       for green       green to the left
//!     v × 2^(-0.3 temperature + 0.1 tint)     for blue        blue to the left
//! v = v + 0.25 highlights × smoothstep(0.25, 1, v)            white moves by a quarter, black does not
//!       + 0.25 shadows × smoothstep(0.25, 1, 1 - v)           the other way round
//! v = 0.5 + (v - 0.5) × 2^contrast                            half to twice the distance from mid gray
//! v = clamp(v, 0, 1)
//! ```
//!
//! read at [`STEPS`] + 1 places and straight in between, which is what `feComponentTransfer` does with a
//! table. Then a matrix over the channels, with the weights of [`luminance`](super::luminance):
//!
//! ```text
//! c = luminance + (c - luminance) × (1 + saturation)          gray at -1, twice as vivid at 1
//! ```
//!
//! Figma describes its sliders only in words (darker and lighter, muted and vivid, black and white, blue
//! and amber, green and magenta, less and more light in the highlights and in the shadows); the ends are
//! chosen to go as far without losing the picture.
use super::luminance;
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use serde_json::Value;

/// Parts of the curves.
pub const STEPS: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Adjust {
    #[serde(skip_serializing_if = "super::is_zero")]
    pub exposure: f32,
    #[serde(skip_serializing_if = "super::is_zero")]
    pub contrast: f32,
    #[serde(skip_serializing_if = "super::is_zero")]
    pub saturation: f32,
    #[serde(skip_serializing_if = "super::is_zero")]
    pub temperature: f32,
    #[serde(skip_serializing_if = "super::is_zero")]
    pub tint: f32,
    #[serde(skip_serializing_if = "super::is_zero")]
    pub highlights: f32,
    #[serde(skip_serializing_if = "super::is_zero")]
    pub shadows: f32,
}

/// What an [`Adjust`] does to straight sRGB: a curve for each channel, then a matrix.
#[derive(Clone, Debug, PartialEq)]
pub struct Curves {
    pub channels: [[f32; STEPS + 1]; 3],
    /// Rows for red, green and blue.
    pub matrix: [[f32; 3]; 3],
}

/// From a JSON value, like paints and for the same reason (`paint/written.rs`).
impl<'de> Deserialize<'de> for Adjust {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let Value::Object(sliders) = Value::deserialize(from)? else {
            return Err(D::Error::custom("`adjust` is an object of sliders"));
        };
        let mut values = [0.0; 7];
        for (key, value) in &sliders {
            let at = Self::KEYS.iter().position(|known| known == key);
            let slider = at.and_then(|at| Some((at, value.as_f64()?)));
            let Some((at, value)) = slider else {
                return Err(D::Error::custom("`adjust` has seven sliders, all numbers"));
            };
            values[at] = value as f32;
        }
        Ok(Self::from(values))
    }
}

/// In the order of [`Adjust::KEYS`].
impl From<[f32; 7]> for Adjust {
    fn from(values: [f32; 7]) -> Self {
        let [
            exposure,
            contrast,
            saturation,
            temperature,
            tint,
            highlights,
            shadows,
        ] = values;
        Self {
            exposure,
            contrast,
            saturation,
            temperature,
            tint,
            highlights,
            shadows,
        }
    }
}

impl Adjust {
    /// The sliders in the order of Figma, by name.
    pub const KEYS: [&'static str; 7] = [
        "exposure",
        "contrast",
        "saturation",
        "temperature",
        "tint",
        "highlights",
        "shadows",
    ];

    fn values(&self) -> [f32; 7] {
        [
            self.exposure,
            self.contrast,
            self.saturation,
            self.temperature,
            self.tint,
            self.highlights,
            self.shadows,
        ]
    }

    /// Whether every slider is within its ends.
    pub fn valid(&self) -> bool {
        self.values().iter().all(|v| (-1.0..=1.0).contains(v))
    }

    /// Whether it leaves every image as it is.
    pub fn is_nothing(&self) -> bool {
        self.values().iter().all(|v| *v == 0.0)
    }

    pub fn curves(&self) -> Curves {
        let [
            exposure,
            contrast,
            saturation,
            temperature,
            tint,
            highlights,
            shadows,
        ] = self.values().map(f64::from);
        let gains = [
            exposure + 0.3 * temperature + 0.1 * tint,
            exposure - 0.2 * tint,
            exposure - 0.3 * temperature + 0.1 * tint,
        ];
        let rise = |v: f64| {
            let t = ((v - 0.25) / 0.75).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let curve = |gain: f64, v: f64| {
            let v = v * gain.exp2();
            let v = v + 0.25 * highlights * rise(v) + 0.25 * shadows * rise(1.0 - v);
            (0.5 + (v - 0.5) * contrast.exp2()).clamp(0.0, 1.0)
        };
        let at = |step: usize| step as f64 / STEPS as f64;
        let row = |channel: usize| {
            let mut one = [0.0; 3];
            one[channel] = 1.0_f32;
            // How much of each channel is in the luminance, and more of its own.
            std::array::from_fn(|from| {
                let mut unit = [0.0; 3];
                unit[from] = 1.0;
                let gray = f64::from(luminance(unit));
                (gray + (f64::from(one[from]) - gray) * (1.0 + saturation)) as f32
            })
        };
        Curves {
            channels: gains.map(|gain| std::array::from_fn(|k| curve(gain, at(k)) as f32)),
            matrix: std::array::from_fn(row),
        }
    }
}

/// What an image is called where its pixels are kept: by its asset, and by what is done to them.
/// Everything that loads one finds both in it again ([`image_of`]).
pub fn image_key<'a>(asset: &'a str, adjust: Option<&Adjust>) -> std::borrow::Cow<'a, str> {
    match adjust {
        None => asset.into(),
        Some(adjust) => {
            let sliders = adjust.values().map(|v| v.to_string());
            format!("{asset}{AND}{}", sliders.join(",")).into()
        }
    }
}

/// No asset has it in its ID.
const AND: char = '?';

/// The asset of an [`image_key`], and what is done to its pixels.
pub fn image_of(key: &str) -> (&str, Option<Adjust>) {
    match key.split_once(AND) {
        None => (key, None),
        Some((asset, adjust)) => {
            let mut sliders = adjust.split(',').map(|v| v.parse().unwrap_or(0.0));
            let sliders = [(); 7].map(|()| sliders.next().unwrap_or(0.0));
            (asset, Some(sliders.into()))
        }
    }
}
