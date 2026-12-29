//! What a node is filled with: one paint, or a list of them, bottom first.
use super::written::read;
use super::{MAX_FILLS, MadePaint, Paint};
use crate::model::{BlendMode, LayoutError};
use crate::util::err;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use serde_json::Value;

/// A paint of a list, and how it is put on those below it and on what is behind the node.
#[derive(Clone, Debug)]
pub struct Fill {
    pub paint: Paint,
    pub blend_mode: BlendMode,
}

impl From<Paint> for Fill {
    fn from(paint: Paint) -> Self {
        Self {
            paint,
            blend_mode: BlendMode::Normal,
        }
    }
}

impl Fill {
    pub fn as_ref(&self) -> (&Paint, BlendMode) {
        (&self.paint, self.blend_mode)
    }

    /// Whether the Canvas2D painter draws it as it is.
    fn is_plain(&self) -> bool {
        self.blend_mode.is_normal() && self.paint.is_plain()
    }
}

/// Without a blend mode it is written like its paint.
impl Serialize for Fill {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(tag = "type", rename = "solid", rename_all = "camelCase")]
        struct Solid<'a> {
            color: &'a str,
            blend_mode: BlendMode,
        }
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Other<'a> {
            #[serde(flatten)]
            paint: &'a Paint,
            blend_mode: BlendMode,
        }
        let blend_mode = self.blend_mode;
        match &self.paint {
            paint if blend_mode.is_normal() => paint.serialize(to),
            Paint::Solid(color) => Solid { color, blend_mode }.serialize(to),
            paint => Other { paint, blend_mode }.serialize(to),
        }
    }
}

impl<'de> Deserialize<'de> for Fill {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        read(Value::deserialize(from)?).map_err(D::Error::custom)
    }
}

/// The property `fill`.
#[derive(Clone, Debug)]
pub enum Fills {
    One(Paint),
    /// Bottom first; none is transparent.
    Many(Vec<Fill>),
}

impl Serialize for Fills {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::One(paint) => paint.serialize(to),
            Self::Many(list) => list.serialize(to),
        }
    }
}

impl<'de> Deserialize<'de> for Fills {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let fills = match Value::deserialize(from)? {
            Value::Array(list) => {
                let list: Result<_, _> = list.into_iter().map(read).collect();
                Self::Many(list.map_err(D::Error::custom)?)
            }
            one => Self::One(Paint::deserialize(one).map_err(D::Error::custom)?),
        };
        Ok(fills)
    }
}

impl Fills {
    /// The `fill` and `extraFills` that a box with it has in a scene. The Canvas2D painter reads
    /// `fill` alone and draws any object there as one of the first two gradients, so one that it does
    /// not know goes on top of a transparent `fill`: it draws nothing for that, and the scene says so
    /// (`CANVAS_NOT_DRAWN`).
    pub fn scene(&self) -> (Paint, Vec<Fill>) {
        self.split(Fill::is_plain)
    }

    /// The same for a vector, which that painter does not draw at all.
    pub fn vector(&self) -> (Paint, Vec<Fill>) {
        self.split(|fill| fill.blend_mode.is_normal())
    }

    /// The bottom one, if it `may` stand alone, and the others.
    fn split(&self, may: impl Fn(&Fill) -> bool) -> (Paint, Vec<Fill>) {
        let mut list = match self {
            Self::One(paint) => vec![paint.clone().into()],
            Self::Many(list) => list.clone(),
        };
        if list.first().is_some_and(may) {
            let bottom = list.remove(0);
            return (bottom.paint, list);
        }
        ("transparent".into(), list)
    }

    /// That of a text, whose glyphs have one paint.
    pub fn text(&self) -> Option<&Paint> {
        match self {
            Self::One(paint) => Some(paint),
            Self::Many(_) => None,
        }
    }

    pub(crate) fn check(&self, text: bool) -> Result<(), LayoutError> {
        match self {
            Self::One(paint) => paint.check(),
            Self::Many(_) if text => Err(err("A list of fills requires a box")),
            Self::Many(list) if list.len() > MAX_FILLS => Err(err("Too many fills")),
            Self::Many(list) => list.iter().try_for_each(|fill| fill.paint.check()),
        }
    }
}

impl Paint {
    /// Whether the painters that only know scene-3's first paints draw it as it is.
    pub fn is_plain(&self) -> bool {
        match self {
            Self::Solid(_) => true,
            Self::Gradient(g) => g.is_plain(),
            Self::Image(_) | Self::Made(_) => false,
        }
    }

    /// `self` seen through `opacity`. Colors have it in their alpha, so that only an image and a
    /// pattern need a field for it.
    pub(super) fn faded(self, opacity: f32) -> Self {
        if opacity >= 1.0 {
            return self;
        }
        match self {
            Self::Solid(color) => Self::Solid(faded(&color, opacity)),
            Self::Gradient(mut gradient) => {
                for (_, color) in gradient.stops_mut() {
                    *color = faded(color, opacity);
                }
                Self::Gradient(gradient)
            }
            Self::Image(mut image) => {
                image.opacity = opacity;
                Self::Image(image)
            }
            Self::Made(mut made) => {
                for color in made.colors_mut() {
                    *color = faded(color, opacity);
                }
                if let MadePaint::Pattern { opacity: own, .. } = &mut made {
                    *own = opacity;
                }
                Self::Made(made)
            }
        }
    }
}

/// `color`, a hex color, with its alpha times `opacity`. Whatever else it is stays for the checks.
fn faded(color: &str, opacity: f32) -> String {
    let hex = |digits: &&str| digits.bytes().all(|b| b.is_ascii_hexdigit());
    let digits = color.strip_prefix('#').filter(hex).unwrap_or_default();
    let byte = |at: usize| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok();
    let nibble = |at: usize| Some(17 * u8::from_str_radix(digits.get(at..=at)?, 16).ok()?);
    let (solid, alpha) = match digits.len() {
        3 => (digits, Some(255)),
        4 => (&digits[..3], nibble(3)),
        6 => (digits, Some(255)),
        8 => (&digits[..6], byte(6)),
        _ => return color.into(),
    };
    let Some(alpha) = alpha else {
        return color.into();
    };
    let mut out = String::from("#");
    for digit in solid.chars() {
        let twice = if solid.len() == 3 { 2 } else { 1 };
        out.extend(std::iter::repeat_n(digit, twice));
    }
    let alpha = (f32::from(alpha) * opacity.clamp(0.0, 1.0)).round() as u8;
    out + &format!("{alpha:02x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(value: Value) -> Fills {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn fills_are_written_as_they_were_read_with_their_opacity_in_the_colors() {
        let stops = json!([[0.0, "#fff"], [1.0, "#00000080"]]);
        let half = json!([[0.0, "#ffffff80"], [1.0, "#00000040"]]);
        for (written, expected) in [
            (json!("#fff"), json!("#fff")),
            (json!([]), json!([])),
            (json!(["#fff", "#0003"]), json!(["#fff", "#0003"])),
            (json!([{"type":"solid","color":"#123"}]), json!(["#123"])),
            (
                json!([{"type":"solid","color":"#1238","opacity":0.5}]),
                json!(["#11223344"]),
            ),
            (
                json!({"type":"solid","color":"#12345680","opacity":0.5}),
                json!("#12345640"),
            ),
            (
                json!([{"type":"solid","color":"#fff","blendMode":"color-burn"}]),
                json!([{"type":"solid","color":"#fff","blendMode":"color-burn"}]),
            ),
            (
                json!([{"type":"conic","stops":stops,"opacity":0.5,"blendMode":"screen"}]),
                json!([{"type":"conic","angle":0.0,"center":[0.5,0.5],"stops":half,"blendMode":"screen"}]),
            ),
            (
                json!([{"type":"image","assetId":"a","opacity":0.5,"blendMode":"normal"}]),
                json!([{"type":"image","assetId":"a","fit":"cover","opacity":0.5}]),
            ),
        ] {
            assert_eq!(json!(read(written.clone())), expected, "{written}");
            assert_eq!(json!(read(expected.clone())), expected, "{expected}");
        }
        for bad in [
            json!({"type":"solid","color":"#fff","blendMode":"multiply"}),
            json!([{"type":"solid","color":"#fff","blendMode":"plus-darker"}]),
            json!([{"type":"solid","color":"#fff","stops":[]}]),
            json!([{"type":"solid"}]),
            json!([{"type":"solid","color":"#fff","opacity":1.5}]),
            json!([["#fff"]]),
        ] {
            assert!(
                serde_json::from_value::<Fills>(bad.clone()).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_color_that_is_none_stays_as_it_is() {
        for color in ["#12é", "#é", "#1é345é", "#ééé", "#xyz", "red", ""] {
            assert_eq!(faded(color, 0.5), *color);
        }
    }

    #[test]
    fn canvas_draws_the_bottom_fill_only_if_it_knows_it() {
        let image = json!({"type":"image","assetId":"a","fit":"cover"});
        let blended = json!({"type":"solid","color":"#fff","blendMode":"multiply"});
        let radial = json!({"type":"radial","center":[0.5,0.5],"radius":null,"stops":[]});
        for (fills, fill, extra) in [
            (json!([]), json!("transparent"), json!([])),
            (json!(["#fff"]), json!("#fff"), json!([])),
            (json!(["#fff", image]), json!("#fff"), json!([image])),
            (json!([radial, "#fff"]), radial.clone(), json!(["#fff"])),
            (
                json!([image, "#fff"]),
                json!("transparent"),
                json!([image, "#fff"]),
            ),
            (
                json!([blended, "#fff"]),
                json!("transparent"),
                json!([blended, "#fff"]),
            ),
        ] {
            let (first, others) = read(fills).scene();
            assert_eq!((json!(first), json!(others)), (fill, extra));
        }
        // A vector has any paint there.
        let (first, others) = read(json!([image, blended])).vector();
        assert_eq!((json!(first), json!(others)), (image, json!([blended])));
        assert_eq!(
            json!(read(json!([blended])).vector().0),
            json!("transparent")
        );
    }
}
