//! What strokes got beyond Task 61 (Task 65): long dash patterns with caps on boxes and paths.
use crate::support::{both, cpu, node, Drawn, Pixels, PARITY};
use fagent_paint_vello::vello_common::kurbo::{flatten, BezPath, PathEl, Point, Rect, Size, Vec2};
use fagent_paint_vello::Corners;
use serde_json::{json, Value};

const GROUND: [u8; 4] = [255, 255, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const CAPS: [&str; 3] = ["butt", "round", "square"];
const PATTERNS: [&[f64]; 5] = [
    &[7.0, 5.5],
    &[9.0, 5.0, 2.0, 5.0],
    &[9.0, 4.5, 2.0, 4.5, 2.0, 4.5],
    &[8.0, 5.0, 5.0, 5.0, 3.0, 5.0, 1.0, 5.0],
    // Dots, with round caps.
    &[0.01, 6.0],
];

/// Every pixel, with its place.
pub fn pixels(of: &Pixels) -> impl Iterator<Item = ((u32, u32), [u8; 4])> + '_ {
    (0..of.height).flat_map(move |y| (0..of.width).map(move |x| ((x, y), of.at(x, y))))
}

pub fn near(a: [u8; 4], b: [u8; 4], most: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= most)
}

fn vector(id: &str, bounds: [f64; 4], look: Value) -> Value {
    let mut own = json!({"viewBox":[0,0,24,24]});
    let look = look.as_object().unwrap().clone();
    own.as_object_mut().unwrap().extend(look);
    node(id, None, "vector", bounds, json!({"vector":own}))
}

/// The icons of Task 61, in `color`.
fn icons(color: &str) -> Vec<Value> {
    let icons = include_str!("../../../vector/fixtures/icons.json");
    let icons: Vec<Value> = serde_json::from_str(icons).unwrap();
    let icons = icons.iter().map(|icon| {
        let mut own = json!({"viewBox":icon["viewBox"],"parts":icon["parts"]});
        if own["parts"].is_null() {
            own["parts"] = json!([{"d":icon["d"]}]);
        }
        if let Some(rule) = icon.get("fillRule") {
            own["parts"][0]["fillRule"] = rule.clone();
        }
        match icon.get("strokeWidth") {
            None => own["fill"] = json!(color),
            Some(width) => own["stroke"] = json!({"color":color,"width":width}),
        }
        own
    });
    icons.collect()
}

/// `nodes` on a white sheet.
fn drawn(nodes: Vec<Value>, scale: f64) -> Drawn {
    let ground = node(
        "ground",
        None,
        "rectangle",
        [0.0, 0.0, 4000.0, 4000.0],
        json!({"fill":"#ffffff"}),
    );
    let mut drawn = Drawn::new([vec![ground], nodes].concat());
    drawn.scale = scale;
    drawn
}

/// On a line: how far along it is, and the direction there.
type Place = (Point, f64, Vec2);

fn nearest<'a>(places: impl Iterator<Item = &'a Place>, at: Point) -> &'a Place {
    let distance = |place: &&Place| (place.0 - at).hypot2();
    let nearest = places.min_by(|a, b| distance(a).total_cmp(&distance(b)));
    nearest.unwrap()
}

/// Dashes along a line, worked out without the code that draws them.
struct Line {
    /// Close to each other.
    places: Vec<Place>,
    length: f64,
    closed: bool,
    lengths: Vec<f64>,
    offset: f64,
    cap: &'static str,
    /// Half of the width.
    half: f64,
    /// Nothing reaches out of the line itself, as in the ring of a box.
    within: bool,
    /// Joins, where it depends on the dash what there is.
    corners: Vec<Point>,
}

impl Line {
    fn walk(path: &BezPath) -> (Vec<Place>, f64) {
        let (mut places, mut length, mut last) = (Vec::new(), 0.0, Point::ZERO);
        let mut start = Point::ZERO;
        flatten(path, 1e-3, |el| {
            let to = match el {
                PathEl::MoveTo(p) => {
                    (last, start) = (p, p);
                    return;
                }
                PathEl::ClosePath => start,
                PathEl::LineTo(p) => p,
                _ => unreachable!("flat"),
            };
            let own = (to - last).hypot();
            if own == 0.0 {
                return;
            }
            let steps = (own / 0.1).ceil();
            for step in 0..steps as usize {
                let part = step as f64 / steps;
                places.push((last.lerp(to, part), length + own * part, (to - last) / own));
            }
            (last, length) = (to, length + own);
        });
        (places, length)
    }

    /// Whether a dash is `at` along the line.
    fn has_dash(&self, at: f64) -> bool {
        let period: f64 = self.lengths.iter().sum();
        let mut rest = (at + self.offset).rem_euclid(period);
        for (i, length) in self.lengths.iter().enumerate() {
            if rest < *length {
                return i % 2 == 0;
            }
            rest -= length;
        }
        false
    }

    /// Where dashes begin and end, with the direction out of them. The end of the line cuts one, but where
    /// a closed line has one before and after it, they are the same.
    fn ends(&self) -> Vec<(Point, Vec2)> {
        let period: f64 = self.lengths.iter().sum();
        let place = |at: f64| {
            let next = self.places.partition_point(|(_, along, _)| *along <= at);
            let (p, along, way) = self.places[next.max(1) - 1];
            (p + way * (at - along), way)
        };
        let mut ends = Vec::new();
        let mut at = -self.offset - ((self.length + self.offset.abs()) / period).ceil() * period;
        while at < self.length {
            for (i, length) in self.lengths.iter().enumerate() {
                for (end, out) in [(at, -1.0), (at + length, 1.0)] {
                    if i % 2 == 0 && end > 1e-6 && end < self.length - 1e-6 {
                        let (p, way) = place(end);
                        ends.push((p, way * out));
                    }
                }
                at += length;
            }
        }
        let at_ends = [self.has_dash(1e-6), self.has_dash(self.length - 1e-6)];
        let joined = self.closed && at_ends == [true; 2];
        for (is_there, at, out) in [(at_ends[0], 0.0, -1.0), (at_ends[1], self.length, 1.0)] {
            if is_there && !joined {
                let (p, way) = place(at);
                ends.push((p, way * out));
            }
        }
        ends
    }

    /// Whether `at` has ink. `near` are the places on the line that may be the nearest one.
    fn covers(&self, near: &[&Place], ends: &[(Point, Vec2)], at: Point) -> bool {
        let nearest = nearest(near.iter().copied(), at);
        let away = (nearest.0 - at).hypot();
        // Beside the line, not beyond its ends.
        let beside = self.closed || (at - nearest.0).dot(nearest.2).abs() < 0.11;
        if away <= self.half && beside && self.has_dash(nearest.1) {
            return true;
        }
        if self.within && away > self.half {
            return false;
        }
        ends.iter().any(|(end, out)| {
            let from = at - *end;
            match self.cap {
                "round" => from.hypot() <= self.half,
                "square" => {
                    // In a ring it reaches from edge to edge, also where that is bent.
                    let wide = if self.within { 1.5 } else { 1.0 } * self.half;
                    (0.0..=self.half).contains(&from.dot(*out)) && from.cross(*out).abs() <= wide
                }
                _ => false,
            }
        })
    }

    /// Fails where `shown`, black on white at `scale`, is anything else than this, but for pixels
    /// that an edge goes through. Returns the numbers of pixels with and without ink.
    fn check(&self, name: &str, shown: &Pixels, scale: f64) -> [usize; 2] {
        let ends = self.ends();
        let mut counts = [0; 2];
        for ((x, y), p) in pixels(shown) {
            let middle = Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
            let at = (middle.to_vec2() / scale).to_point();
            let near_corner =
                |corner: &Point| (*corner - at).hypot() < 1.6 * self.half + 1.0 / scale;
            if self.corners.iter().any(near_corner) {
                continue;
            }
            let away = (nearest(self.places.iter(), at).0 - at).hypot();
            if away > 1.5 * self.half + 1.3 / scale {
                // A square reaches no further.
                assert_eq!(p, GROUND, "{name} at {x}, {y}");
                counts[1] += 1;
                continue;
            }
            // No other place is nearer to anything less than 1.3 device px from here.
            let least = away + 2.6 / scale;
            let around = self
                .places
                .iter()
                .filter(|(p, ..)| (*p - at).hypot() <= least);
            let around: Vec<&Place> = around.collect();
            let mut covered = (0..49).map(|i| {
                let by = Vec2::new(f64::from(i % 7) - 3.0, f64::from(i / 7) - 3.0) * 0.3;
                let at = (middle + by).to_vec2() / scale;
                self.covers(&around, &ends, at.to_point())
            });
            let is_covered = covered.next().unwrap();
            if covered.any(|other| other != is_covered) {
                continue;
            }
            let expected = if is_covered { BLACK } else { GROUND };
            // Vello makes lines of curves, up to a quarter of a px beside them.
            assert!(near(p, expected, 64), "{name} at {x}, {y}: {p:?}");
            counts[usize::from(!is_covered)] += 1;
        }
        counts
    }
}

#[test]
fn dashes_of_a_box_are_where_an_independent_walk_has_them() {
    const BOX: [f64; 4] = [8.0, 8.0, 74.0, 46.0];
    let shapes = [
        ([0.0; 4], 0.0),
        ([16.0, 5.0, 23.0, 0.0], 0.0),
        ([14.0; 4], 0.6),
        ([18.0; 4], 1.0),
    ];
    let mut ink = 0;
    for (i, (radii, smoothing)) in shapes.into_iter().enumerate() {
        for (k, lengths) in PATTERNS.into_iter().enumerate() {
            let cap = CAPS[(i + k) % 3];
            let offset = [0.0, 3.5, -8.0][(i + 2 * k) % 3];
            let mut stroke = json!({"color":["#000","#000","#000","#000"],"width":[4,4,4,4],
                "align":"center","dash":lengths[..2],"dashOffset":offset,"cap":cap});
            if lengths.len() > 2 {
                stroke["dashes"] = json!(lengths);
            }
            let look = json!({"stroke":stroke,"radius":radii,"cornerSmoothing":smoothing});
            let boxed = drawn(vec![node("b", None, "rectangle", BOX, look)], 3.0);
            let name = format!("dash-box-{i}-{k}-{cap}");
            let shown = both(&name, &boxed, (270, 186), PARITY);
            // A stroke in the middle runs along the outline of the box.
            let [x, y, w, h] = BOX;
            let size = Size::new(w, h);
            let sharp = |i| {
                let (right, below) = (i == 1 || i == 2, i > 1);
                Point::new(if right { x + w } else { x }, if below { y + h } else { y })
            };
            let path = Corners::new(size, radii.map(f64::from), smoothing);
            let path = path.path(Rect::from_origin_size((x, y), size));
            let (places, length) = Line::walk(&path);
            let line = Line {
                places,
                length,
                closed: true,
                lengths: lengths.to_vec(),
                offset,
                cap,
                half: 2.0,
                within: true,
                corners: (0..4).filter(|i| radii[*i] == 0.0).map(sharp).collect(),
            };
            ink += line.check(&name, &shown, 3.0)[0];
        }
    }
    assert!(ink > 15_000, "{ink}");
}

#[test]
fn dashes_of_a_path_are_where_an_independent_walk_has_them() {
    // Without corners: a join is no part of the pattern.
    let paths = [
        "M12 2A10 10 0 0 1 12 22A10 10 0 0 1 12 2z",
        "M3 20C3 4 21 20 21 4",
        "M2 12h20",
    ];
    let mut ink = 0;
    for (i, d) in paths.into_iter().enumerate() {
        for (k, lengths) in PATTERNS.into_iter().enumerate() {
            let cap = CAPS[(i + k) % 3];
            // View box units, a quarter of a px.
            let lengths: Vec<f64> = lengths.iter().map(|length| length / 4.0).collect();
            let offset = [0.0, 1.25, -3.0][(i + 2 * k) % 3];
            let stroke =
                json!({"color":"#000","width":1,"cap":cap,"dash":lengths,"dashOffset":offset});
            let look = json!({"stroke":stroke,"parts":[{"d":d}]});
            let shown = drawn(vec![vector("v", [0.0, 0.0, 96.0, 96.0], look)], 2.0);
            let name = format!("dash-path-{i}-{k}-{cap}");
            let shown = both(&name, &shown, (192, 192), PARITY);
            let (places, length) = Line::walk(&BezPath::from_svg(d).unwrap());
            let line = Line {
                places,
                length,
                closed: d.ends_with('z'),
                lengths,
                offset,
                cap,
                half: 0.5,
                within: false,
                corners: Vec::new(),
            };
            ink += line.check(&name, &shown, 8.0)[0];
        }
    }
    assert!(ink > 8_000, "{ink}");
}

/// A cap in a translucent dash is not seen on it.
#[test]
fn a_dash_and_its_caps_are_one() {
    for cap in ["round", "square"] {
        let stroke = json!({"color":["#ff000080","#ff000080","#ff000080","#ff000080"],
            "width":[8,8,8,8],"align":"inside","dash":[20,14],"cap":cap});
        let look = json!({"stroke":stroke,"radius":20});
        let bounds = [10.0, 10.0, 160.0, 90.0];
        let boxed = drawn(vec![node("b", None, "rectangle", bounds, look)], 2.0);
        let shown = both("dash-one", &boxed, (360, 220), PARITY);
        let half = pixels(&shown).filter(|(_, p)| near(*p, [255, 127, 127, 255], 1));
        assert!(half.count() > 6_000);
        for ((x, y), p) in pixels(&shown) {
            assert!(p[1] >= 125, "{cap} at {x}, {y}: {p:?}");
        }
    }
}

/// Icons with every look in a frame that clips them, and boxes with every cap.
fn board() -> Vec<Value> {
    let frame = json!({"fill":"#f3f4f6","clip":true,"radius":28});
    let mut nodes = vec![node("f", None, "frame", [5.0, 5.0, 290.0, 230.0], frame)];
    for (k, mut icon) in icons("#1f2a44").into_iter().enumerate() {
        let unit = icon["viewBox"][2].as_f64().unwrap() / 24.0;
        if k % 3 == 0 {
            icon["stroke"] = json!({"color":"#7a2ad0","width":2.0 * unit,"join":"miter","miterLimit":10,
                "dash":[3.0 * unit, unit, unit, unit],"cap":CAPS[k / 3 % 3]});
        }
        let at = [
            -8.0 + 41.0 * (k % 7) as f64,
            -4.0 + 66.0 * (k / 7) as f64,
            48.0,
            48.0,
        ];
        let mut icon = vector(&k.to_string(), at, icon);
        icon["parentId"] = json!("f");
        icon["opacity"] = json!([1.0, 0.6][k % 2]);
        nodes.push(icon);
    }
    for (k, cap) in CAPS.into_iter().enumerate() {
        let lengths = PATTERNS[k + 1];
        let stroke = json!({"color":["#e11d48c0","#e11d48c0","#e11d48c0","#e11d48c0"],"width":[4,4,4,4],
            "align":"center","dash":lengths[..2],"dashes":lengths,"cap":cap,"dashOffset":3});
        let look = json!({"stroke":stroke,"radius":16,"cornerSmoothing":0.6});
        let at = [-20.0 + 105.0 * k as f64, 150.0, 90.0, 70.0];
        nodes.push(node(&format!("b{k}"), Some("f"), "rectangle", at, look));
    }
    nodes
}

#[test]
fn a_board_and_an_export_look_alike() {
    for scale in [1.0, 1.5] {
        let size = ((300.0 * scale) as u16, (240.0 * scale) as u16);
        let with = |direct: bool, viewport: Option<Rect>| {
            let mut drawn = drawn(board(), scale);
            drawn.options.direct = direct;
            drawn.options.viewport = viewport;
            drawn
        };
        let name = format!("vector-board-{scale}");
        let layered = both(&name, &with(false, None), size, PARITY);
        let direct = both(&format!("{name}-direct"), &with(true, None), size, PARITY);
        let apart = layered.apart(&direct);
        assert!(apart.most <= 8, "{scale}: {apart:?}");
        // A part of it, culled, is the same part, but for what the filter does at its own edge.
        let view = Rect::new(60.0, 40.0, 180.0, 150.0);
        let culled = cpu(&with(false, Some(view)), size);
        for ((x, y), p) in pixels(&layered) {
            if view.contains((f64::from(x) + 0.5, f64::from(y) + 0.5)) {
                assert!(near(culled.at(x, y), p, 2), "{scale} at {x}, {y}");
            }
        }
    }
}
