//! How a node is put where it is seen: turned and mirrored about the middle of its box (`rotate`,
//! `flip`), and painted several times (`repeat`). Layout knows nothing of it, as with a CSS
//! `transform`: `bounds` are those of the upright node, and so are those of all that is in it.
use super::{Bounds, SceneNode};
use fagent_vector::kurbo::{Affine, Point};
use serde::{Deserialize, Deserializer, Serialize};

/// Furthest turn, degrees, in both directions.
pub const MAX_TURN: f32 = 360.0;

/// Most times that one node is painted, itself included.
pub const MAX_REPEATS: u32 = 100;

/// Furthest step of a linear repeat, px, in both directions.
pub const MAX_STEP: f32 = 10_000.0;

/// How often more than once the nodes of one root frame are painted, all repeats in it together. In a
/// repeat that is in another both count.
pub const MAX_COPIED_NODES: usize = 2_000;

/// Which sides of a node change places, before it is turned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Flip {
    #[default]
    None,
    /// Left and right.
    X,
    /// Top and bottom.
    Y,
    Xy,
}

impl Flip {
    pub fn is_none(&self) -> bool {
        *self == Self::None
    }

    /// The factors of a CSS `scale` that does it.
    pub fn scale(self) -> [f64; 2] {
        match self {
            Self::None => [1.0, 1.0],
            Self::X => [-1.0, 1.0],
            Self::Y => [1.0, -1.0],
            Self::Xy => [-1.0, -1.0],
        }
    }
}

pub(super) fn no_flip(flip: &Option<Flip>) -> bool {
    flip.is_none_or(|flip| flip.is_none())
}

/// Whether a turn by `degrees` ends where it began.
pub fn is_whole_turn(degrees: f32) -> bool {
    degrees % 360.0 == 0.0
}

/// The places a node is painted at, itself the first of `count`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Repeat {
    /// Each `offset` px further than the one before.
    Linear { count: u32, offset: [f32; 2] },
    /// Each turned by `angle` degrees more than the one before: by 360 / `count` when it is left out,
    /// which goes around once. About `center`, in parts of the box.
    Radial {
        count: u32,
        #[serde(default = "middle", skip_serializing_if = "is_middle")]
        center: [f32; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        angle: Option<f32>,
    },
}

fn middle() -> [f32; 2] {
    [0.5; 2]
}

fn is_middle(center: &[f32; 2]) -> bool {
    *center == middle()
}

/// A repeat as it is written: one record with the keys of both kinds. A derived reader of the enum is
/// several times as large in the viewer's engine.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    #[serde(rename = "type")]
    kind: Kind,
    count: u32,
    offset: Option<[f32; 2]>,
    center: Option<[f32; 2]>,
    angle: Option<f32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Linear,
    Radial,
}

impl<'de> Deserialize<'de> for Repeat {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let Written {
            kind,
            count,
            offset,
            center,
            angle,
        } = Written::deserialize(from)?;
        let repeat = match (kind, offset, center, angle) {
            (Kind::Linear, Some(offset), None, None) => Ok(Self::Linear { count, offset }),
            (Kind::Linear, None, ..) => Err("missing field `offset`"),
            (Kind::Radial, None, center, angle) => Ok(Self::Radial {
                count,
                center: center.unwrap_or_else(middle),
                angle,
            }),
            _ => Err("a key that no such repeat takes"),
        };
        repeat.map_err(<D::Error as serde::de::Error>::custom)
    }
}

/// `repeat` as authored: `"none"` takes away that of a component.
#[derive(Clone, Debug, PartialEq)]
pub struct RepeatProp(pub Option<Repeat>);

impl RepeatProp {
    pub(super) fn is_none(repeat: &Option<Self>) -> bool {
        repeat.as_ref().is_none_or(|repeat| repeat.0.is_none())
    }
}

impl Serialize for RepeatProp {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match &self.0 {
            Some(repeat) => repeat.serialize(to),
            None => to.serialize_str("none"),
        }
    }
}

impl<'de> Deserialize<'de> for RepeatProp {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(from)?;
        if value == "none" {
            return Ok(Self(None));
        }
        let repeat = Repeat::deserialize(value);
        let repeat = repeat.map_err(<D::Error as serde::de::Error>::custom)?;
        Ok(Self(Some(repeat)))
    }
}

impl Repeat {
    pub fn count(&self) -> u32 {
        match self {
            Self::Linear { count, .. } | Self::Radial { count, .. } => *count,
        }
    }

    /// Whether it is within the limits.
    pub fn valid(&self) -> bool {
        let within = |v: &f32, most: f32| v.is_finite() && v.abs() <= most;
        let own = match self {
            Self::Linear { offset, .. } => offset.iter().all(|v| within(v, MAX_STEP)),
            Self::Radial { center, angle, .. } => {
                center.iter().all(|v| within(v, 100.0))
                    && angle.is_none_or(|angle| within(&angle, MAX_TURN))
            }
        };
        own && (2..=MAX_REPEATS).contains(&self.count())
    }

    /// From where a node with the box `bounds` is to where it is painted, first itself.
    pub fn places(&self, bounds: &Bounds) -> Vec<Affine> {
        let at = |k: u32| match self {
            _ if k == 0 => Affine::IDENTITY,
            Self::Linear { offset, .. } => {
                let [x, y] = offset.map(|v| f64::from(v) * f64::from(k));
                Affine::translate((x, y))
            }
            Self::Radial {
                count,
                center,
                angle,
            } => {
                // Together they go around exactly, whatever a part of that rounds to.
                let degrees = match angle {
                    Some(angle) => f64::from(*angle) * f64::from(k),
                    None => 360.0 * f64::from(k) / f64::from(*count),
                };
                about(point_in(bounds, *center), turned(degrees))
            }
        };
        (0..self.count()).map(at).collect()
    }
}

/// A turn by `degrees` clockwise about the origin. A quarter of a turn is exact, so that what is
/// upright or level stays that.
pub fn turned(degrees: f64) -> Affine {
    let degrees = degrees.rem_euclid(360.0);
    let [cos, sin] = match degrees {
        0.0 => [1.0, 0.0],
        90.0 => [0.0, 1.0],
        180.0 => [-1.0, 0.0],
        270.0 => [0.0, -1.0],
        _ => [degrees.to_radians().cos(), degrees.to_radians().sin()],
    };
    Affine::new([cos, sin, -sin, cos, 0.0, 0.0])
}

fn about(center: Point, turn: Affine) -> Affine {
    Affine::translate(center.to_vec2()) * turn * Affine::translate(-center.to_vec2())
}

fn point_in(b: &Bounds, [x, y]: [f32; 2]) -> Point {
    let at = |from: f32, side: f32, part: f32| f64::from(from) + f64::from(side) * f64::from(part);
    Point::new(at(b.x, b.width, x), at(b.y, b.height, y))
}

impl SceneNode {
    /// Whether it is seen turned or mirrored.
    pub fn is_turned(&self) -> bool {
        self.rotate != 0.0 || !self.flip.is_none()
    }

    /// From where layout put the node, and everything in it, to where that is seen in its parent; `None`
    /// when that is the same. First it is mirrored, then turned, as CSS does it with `scale` and `rotate`.
    pub fn turn(&self) -> Option<Affine> {
        self.is_turned().then(|| {
            let [x, y] = self.flip.scale();
            let turn = turned(self.rotate.into()) * Affine::scale_non_uniform(x, y);
            about(point_in(&self.bounds, middle()), turn)
        })
    }

    /// The corners of its box as they are seen in its parent, from the one that is its top left when
    /// it is upright, clockwise then.
    pub fn corners(&self) -> [Point; 4] {
        let b = &self.bounds;
        let at = self.turn().unwrap_or_default();
        [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|part| at * point_in(b, part))
    }
}

/// How often more than once the nodes of a frame are painted, all together: what [`MAX_COPIED_NODES`] is a
/// limit for. `nodes` have an ID, that of their parent, and a repeat, parents before what is in them.
pub fn copied_nodes<'a>(
    nodes: impl Iterator<Item = (&'a str, Option<&'a str>, Option<&'a Repeat>)>,
) -> usize {
    let mut times: std::collections::HashMap<&str, usize> = Default::default();
    let mut copied = 0_usize;
    for (id, parent, repeat) in nodes {
        let around = parent.and_then(|id| times.get(id)).copied().unwrap_or(1);
        let own = repeat.map_or(1, |repeat| repeat.count() as usize);
        let all = around.saturating_mul(own);
        if all > 1 {
            times.insert(id, all);
            copied = copied.saturating_add(all - 1);
        }
    }
    copied
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn node(look: Value) -> SceneNode {
        let mut node = json!({"id":"a","parentId":null,"kind":"frame",
            "bounds":{"x":10,"y":20,"width":40,"height":20},"lines":[],"fontId":null,"fontSize":16,
            "lineHeight":24,"assetId":null,"fit":"contain","opacity":1,"clip":false,"radius":0,
            "crop":null,"fill":"#fff"});
        let look = look.as_object().unwrap().clone();
        node.as_object_mut().unwrap().extend(look);
        serde_json::from_value(node).unwrap()
    }

    fn corners(look: Value) -> [(f64, f64); 4] {
        let round = |v: f64| (v * 1000.0).round() / 1000.0;
        node(look).corners().map(|p| (round(p.x), round(p.y)))
    }

    #[test]
    fn a_box_turns_clockwise_about_its_middle_after_it_is_mirrored() {
        let upright = [(10.0, 20.0), (50.0, 20.0), (50.0, 40.0), (10.0, 40.0)];
        let [a, b, c, d] = upright;
        assert_eq!(corners(json!({})), upright);
        assert!(node(json!({})).turn().is_none());
        assert_eq!(corners(json!({"flip":"x"})), [b, a, d, c]);
        assert_eq!(corners(json!({"flip":"y"})), [d, c, b, a]);
        assert_eq!(corners(json!({"flip":"xy"})), [c, d, a, b]);
        assert_eq!(corners(json!({"rotate":180})), [c, d, a, b]);
        // The top left corner goes to the top right.
        let level = [(40.0, 10.0), (40.0, 50.0), (20.0, 50.0), (20.0, 10.0)];
        assert_eq!(corners(json!({"rotate":90})), level);
        assert_eq!(corners(json!({"rotate":-270})), level);
        let [a, b, c, d] = level;
        assert_eq!(corners(json!({"rotate":90,"flip":"x"})), [b, a, d, c]);
        let half = 0.5_f64.sqrt();
        let (dx, dy) = ((-20.0 * half + 10.0 * half), (-20.0 * half - 10.0 * half));
        let (x, y) = corners(json!({"rotate":45}))[0];
        assert!((x - 30.0 - dx).abs() < 1e-3 && (y - 30.0 - dy).abs() < 1e-3);
        // Quarters are exact.
        for angle in [90.0, 180.0, 270.0, -90.0, 450.0] {
            let parts = turned(angle).as_coeffs();
            assert!(parts.iter().all(|v| v.fract() == 0.0), "{angle}");
        }
    }

    #[test]
    fn copies_go_on_from_the_node_itself() {
        let places = |repeat: Value| {
            let n = node(json!({"repeat":repeat}));
            let places = n.repeat.as_ref().unwrap().places(&n.bounds);
            let corner = |at: &Affine| {
                let p = *at * Point::new(10.0, 20.0);
                (p.x.round(), p.y.round())
            };
            assert_eq!(places[0], Affine::IDENTITY);
            places.iter().map(corner).collect::<Vec<_>>()
        };
        let linear = json!({"type":"linear","count":3,"offset":[5,-2]});
        assert_eq!(places(linear), [(10.0, 20.0), (15.0, 18.0), (20.0, 16.0)]);
        // Four times around the middle, 30, 30.
        let around = places(json!({"type":"radial","count":4}));
        assert_eq!(
            around,
            [(10.0, 20.0), (40.0, 10.0), (50.0, 40.0), (20.0, 50.0)]
        );
        // From one to the next about the top left corner, which stays.
        let fan = json!({"type":"radial","count":3,"center":[0,0],"angle":-15});
        assert_eq!(places(fan), [(10.0, 20.0); 3]);
    }

    #[test]
    fn a_repeat_is_read_as_it_is_written_and_has_limits() {
        for own in [
            json!({"type":"linear","count":2,"offset":[0.5,-3.0]}),
            json!({"type":"radial","count":100}),
            json!({"type":"radial","count":7,"center":[0.0,1.5],"angle":12.5}),
        ] {
            let read: Repeat = serde_json::from_value(own.clone()).unwrap();
            assert!(read.valid());
            assert_eq!(serde_json::to_value(&read).unwrap(), own);
        }
        let read = |own: Value| serde_json::from_value::<Repeat>(own);
        for wrong in [
            json!({"type":"linear","count":2}),
            json!({"type":"radial","count":2,"offset":[1,1]}),
            json!({"type":"linear","count":2,"offset":[1,1],"angle":3}),
            json!({"type":"linear","count":-2,"offset":[1,1]}),
        ] {
            assert!(read(wrong.clone()).is_err(), "{wrong}");
        }
        for much in [
            json!({"type":"linear","count":1,"offset":[1,1]}),
            json!({"type":"linear","count":101,"offset":[1,1]}),
            json!({"type":"linear","count":2,"offset":[1,20000]}),
            json!({"type":"radial","count":2,"angle":361}),
        ] {
            assert!(!read(much.clone()).unwrap().valid(), "{much}");
        }
        let none: RepeatProp = serde_json::from_value(json!("none")).unwrap();
        assert!(none.0.is_none() && serde_json::to_value(&none).unwrap() == "none");
    }

    #[test]
    fn copies_of_copies_multiply() {
        let of = |count| Repeat::Linear {
            count,
            offset: [1.0; 2],
        };
        let (three, five) = (of(3), of(5));
        let nodes = [
            ("root", None, None),
            ("a", Some("root"), Some(&three)),
            ("b", Some("a"), None),
            ("c", Some("a"), Some(&five)),
            ("d", Some("c"), None),
            ("e", Some("root"), None),
        ];
        assert_eq!(copied_nodes(nodes.into_iter()), 2 + 2 + 14 + 14);
    }
}
