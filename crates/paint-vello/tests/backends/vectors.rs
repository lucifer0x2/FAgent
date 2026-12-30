//! What strokes and vectors got beyond Task 61 (Task 65, P5): long dash patterns with caps on boxes
//! and paths, paints of a vector's stroke, and shadows of what a vector paints.
use crate::support::{both, cpu, node, Drawn, Pixels, PARITY};
use crate::text::{blur, halves, near, pixels};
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
    drawn.assets.push(halves());
    drawn
}

fn sweep(colors: [&str; 2]) -> Value {
    json!({"type":"linear","angle":90,"stops":[[0,colors[0]],[1,colors[1]]]})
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

/// A cap in a translucent dash, or one with a paint, is not seen on it.
#[test]
fn a_dash_and_its_caps_are_one() {
    for cap in ["round", "square"] {
        for paint in [None, Some(sweep(["#ff000080", "#ff000080"]))] {
            let mut stroke = json!({"color":["#ff000080","#ff000080","#ff000080","#ff000080"],
                "width":[8,8,8,8],"align":"inside","dash":[20,14],"cap":cap});
            if let Some(paint) = paint {
                stroke["paint"] = paint;
            }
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
}

#[test]
fn a_stroke_of_a_vector_takes_every_paint_over_the_box_of_its_node() {
    let paints = [
        sweep(["#ff0000", "#0000ff"]),
        json!({"type":"radial","center":[0.3,0.5],"radius":[90,40],"angle":20,"stops":[[0,"#fc0"],[1,"#07f"]]}),
        json!({"type":"conic","stops":[[0,"#fc0"],[0.5,"#07f"],[1,"#fc0"]]}),
        json!({"type":"diamond","stops":[[0,"#fc0"],[1,"#07f"]]}),
        json!({"type":"image","assetId":"halves","fit":"fit"}),
    ];
    // Wider than the view box, so that its units are not those of the node.
    const BOX: [f64; 4] = [10.0, 10.0, 160.0, 96.0];
    // An image is stretched over all that the stroke may cover: 4 px for a unit, half its width on each side.
    const WHOLE: [f64; 4] = [2.0, 2.0, 176.0, 112.0];
    let icon = |color: Value, more: Value| {
        let mut stroke = json!({"color":color,"width":4});
        let more = more.as_object().unwrap().clone();
        stroke.as_object_mut().unwrap().extend(more);
        // The second part has a solid of its own, the third a width.
        let parts = json!([{"d":"M2 6h20"},{"d":"M2 12h20","stroke":{"color":"#00ff00"}},
            {"d":"M2 18h20","stroke":{"width":2}}]);
        drawn(
            vec![vector("v", BOX, json!({"stroke":stroke,"parts":parts}))],
            1.0,
        )
    };
    let size = (180, 116);
    for (i, paint) in paints.into_iter().enumerate() {
        for more in [json!({}), json!({"dash":[3,5,1,5]})] {
            let shown = both(
                &format!("vector-stroke-{i}"),
                &icon(paint.clone(), more.clone()),
                size,
                PARITY,
            );
            let over = if paint["type"] == "image" { WHOLE } else { BOX };
            let boxed = node("b", None, "rectangle", over, json!({"fill":paint}));
            let boxed = cpu(&drawn(vec![boxed], 1.0), size);
            let solid = cpu(&icon(json!("#000"), more.clone()), size);
            let (mut inside, mut own) = (0, 0);
            for ((x, y), p) in pixels(&solid) {
                match p {
                    BLACK => {
                        let expected = boxed.at(x, y);
                        assert!(
                            near(shown.at(x, y), expected, 3),
                            "{i} at {x}, {y}: {:?}",
                            shown.at(x, y)
                        );
                        inside += 1;
                    }
                    [0, 255, 0, 255] => {
                        assert_eq!(shown.at(x, y), p);
                        own += 1;
                    }
                    _ => {}
                }
            }
            assert!(inside > 900 && own > 700, "{i}: {inside} {own}");
        }
    }
}

/// Each icon of Task 61: its shadow against a Gaussian of its own alpha, on places all over it.
#[test]
fn a_shadow_is_the_blur_of_the_icon() {
    const SIDE: f64 = 48.0;
    let place = |k: usize| {
        [
            30.0 + 100.0 * (k % 7) as f64,
            30.0 + 100.0 * (k / 7) as f64,
            SIDE,
            SIDE,
        ]
    };
    let size = (720, 220);
    let sheet = |change: &dyn Fn(&mut Value)| {
        let nodes = icons("#000000")
            .into_iter()
            .enumerate()
            .map(|(k, mut icon)| {
                // All of it in black, however faint: a shadow has its own strength.
                for part in icon["parts"].as_array_mut().unwrap() {
                    let part = part.as_object_mut().unwrap();
                    part.remove("opacity");
                    if part.get("fill").is_some_and(|fill| fill != "none") {
                        part.insert("fill".into(), json!("#000000"));
                    }
                }
                change(&mut icon);
                vector(&k.to_string(), place(k), icon)
            });
        drawn(nodes.collect(), 1.0)
    };
    let sharp = cpu(&sheet(&|_| {}), size);
    for (sigma, strength) in [(2.0, 1.0), (4.0, 0.5)] {
        // Moved away, out of the picture: only what it casts is seen.
        let alpha = (strength * 255.0_f64).round() as u8;
        let shadow = json!([{"x":2000,"blur":2.0 * sigma,"color":format!("#000000{alpha:02x}")}]);
        let mut soft = sheet(&|icon| icon["shadow"] = shadow.clone());
        for node in &mut soft.scene.nodes[1..] {
            node.bounds.x -= 2000.0;
        }
        let soft = both(&format!("vector-shadow-{sigma}"), &soft, size, PARITY);
        let (mut worst, mut most) = (0.0_f64, 0.0_f64);
        for k in 0..14 {
            let [x, y, ..] = place(k);
            for at in (0..100).map(|i| (x + 6.0 * f64::from(i % 10), y + 6.0 * f64::from(i / 10))) {
                let at = (at.0 as u32 - 4, at.1 as u32 - 4);
                let ink = 255.0 - f64::from(soft.at(at.0, at.1)[0]);
                let expected = strength * blur(&sharp, sigma, at);
                worst = worst.max((ink - expected).abs());
                most = most.max(expected);
            }
        }
        println!("{sigma}: {worst} of {most}");
        assert!(worst <= 4.0 && most > 60.0, "{sigma}: {worst}, {most}");
    }
}

#[test]
fn a_shadow_has_the_outline_of_what_is_painted() {
    // A ring by the even-odd rule and a stroke that is seen through: not their box.
    let parts = json!([{"d":"M2 2h20v20H2zM8 8h8v8H8z","fillRule":"evenodd","fill":"#ff000040"},
        {"d":"M12 12h30","fill":"none","stroke":{"color":"#0000ff20","width":2,"cap":"butt"}},
        {"d":"M0 0h60v60H0z","fill":"none"},{"d":"M0 0h60v60H0z","fill":"#00000000"}]);
    let hard = json!([{"x":100,"y":4,"color":"#00ff0080"}]);
    let look = json!({"parts":parts,"shadow":hard});
    let shown = drawn(vec![vector("v", [10.0, 10.0, 48.0, 48.0], look)], 1.0);
    let shown = both("vector-hard", &shown, (260, 100), PARITY);
    let half = [127, 255, 127, 255];
    let at = |x: f64, y: f64| shown.at((110.0 + 2.0 * x) as u32, (14.0 + 2.0 * y) as u32);
    for (x, y, color) in [
        (4.0, 4.0, half),
        // The stroke and the ring overlap, and are one.
        (18.0, 12.0, half),
        (30.0, 12.0, half),
        // In the hole there is the stroke only.
        (10.0, 9.0, GROUND),
        (14.0, 12.0, half),
        (10.0, 12.0, GROUND),
        (0.5, 0.5, GROUND),
        (45.0, 40.0, GROUND),
        (43.0, 12.0, GROUND),
    ] {
        assert!(near(at(x, y), color, 1), "{x}, {y}: {:?}", at(x, y));
    }
    // The first is on top.
    let two = json!([{"x":100,"color":"#00ff00"},{"x":100,"color":"#ff0000"}]);
    let look = json!({"parts":[{"d":"M0 0h24v24H0z"}],"shadow":two});
    let two = cpu(
        &drawn(vec![vector("v", [10.0, 10.0, 48.0, 48.0], look)], 1.0),
        (260, 100),
    );
    assert_eq!(two.at(130, 30), [0, 255, 0, 255]);
    // An open path is closed where it is filled, also by a computed shadow.
    let open = json!({"parts":[{"d":"M2 2h20v20"}],"shadow":[{"blur":6,"color":"#000"}]});
    let mut open = drawn(vec![vector("v", [10.0, 10.0, 48.0, 48.0], open)], 2.0);
    let filtered = cpu(&open, (140, 140));
    open.options.widest_blur = 1.0;
    let apart = filtered.apart(&both("vector-open", &open, (140, 140), PARITY));
    assert!(apart.most <= 6, "{apart:?}");
}

/// Beyond the widest filter a shadow is computed, and looks like the one of the filter.
#[test]
fn a_shadow_too_wide_for_the_filter_looks_the_same() {
    let shadow = json!([{"x":4,"y":6,"blur":10,"color":"#13182acc"}]);
    // A hole by the even-odd rule alone, wide enough to be seen in the blur.
    let ring = json!({"viewBox":[0,0,24,24],"fill":"#17324d",
        "parts":[{"d":"M0 0h24v24H0zM4 4h16v16H4z","fillRule":"evenodd"}]});
    let all = [vec![ring], icons("#17324d")].concat();
    for (k, mut icon) in all.into_iter().enumerate() {
        icon["shadow"] = shadow.clone();
        let scale = [2.0, 5.3][k % 2];
        let size = ((80.0 * scale) as u16, (80.0 * scale) as u16);
        let mut wide = drawn(vec![vector("v", [14.0, 12.0, 48.0, 48.0], icon)], scale);
        let filtered = cpu(&wide, size);
        wide.options.widest_blur = 1.0;
        let computed = both(&format!("vector-wide-{k}"), &wide, size, PARITY);
        let apart = filtered.apart(&computed);
        assert!(apart.most <= 6, "{k}: {apart:?}");
        // A part of it is the same part.
        let view = Rect::new(20.0, 24.0, 21.0 + 20.0 * scale, 25.0 + 20.0 * scale);
        wide.options.viewport = Some(view);
        let part = cpu(&wide, size);
        for ((x, y), p) in pixels(&computed) {
            if view.contains((f64::from(x), f64::from(y))) {
                assert!(near(part.at(x, y), p, 2), "{k} at {x}, {y}");
            }
        }
    }
}

#[test]
fn opacity_takes_a_vector_and_its_shadow_as_one() {
    let of = |opacity: f64| {
        let look = json!({"fill":"#ff0000","parts":[{"d":"M4 4h12v12H4z"}],
            "shadow":[{"x":8,"y":6,"color":"#00ff00"}]});
        let mut icon = vector("v", [10.0, 10.0, 48.0, 48.0], look);
        icon["opacity"] = json!(opacity);
        drawn(vec![icon], 1.0)
    };
    let whole = cpu(&of(1.0), (80, 80));
    let half = both("vector-half", &of(0.5), (80, 80), PARITY);
    for ((x, y), p) in pixels(&whole) {
        let expected = p.map(|v| ((u16::from(v) + 255) / 2) as u8);
        assert!(near(half.at(x, y), expected, 2), "{x}, {y}");
    }
}

#[test]
fn culling_counts_the_shadow_of_a_vector() {
    let look = |y: f64| json!({"parts":[{"d":"M0 0h24v24H0z"}],"shadow":[{"y":y,"blur":4,"color":"#000"}]});
    // Not where the shadow of its box would be: the ink is a tenth of it.
    let small = json!({"parts":[{"d":"M0 0h24v2H0z"}],"shadow":[{"y":-20,"color":"#000"}]});
    for (look, y, shows) in [
        (look(80.0), -60.0, true),
        (look(80.0), -150.0, false),
        (small, 100.0, false),
    ] {
        let nodes = vec![vector("v", [10.0, y, 48.0, 48.0], look)];
        let mut all = drawn(nodes, 1.0);
        let shown = cpu(&all, (80, 60));
        assert_eq!(pixels(&shown).any(|(_, p)| p != GROUND), shows, "{y}");
        all.options.viewport = Some(Rect::new(0.0, 0.0, 80.0, 60.0));
        assert_eq!(cpu(&all, (80, 60)).rgba, shown.rgba, "{y}");
    }
}

/// Icons with every look in a frame that clips them, and boxes with every cap.
fn board() -> Vec<Value> {
    let dusk = sweep(["#7a2ad0", "#ff7a18"]);
    let soft = json!([{"y":3,"blur":7,"color":"#13182acc"},{"x":2,"y":2,"color":"#ff2d5580"}]);
    let frame = json!({"fill":"#f3f4f6","clip":true,"radius":28});
    let mut nodes = vec![node("f", None, "frame", [5.0, 5.0, 290.0, 230.0], frame)];
    for (k, mut icon) in icons("#1f2a44").into_iter().enumerate() {
        icon["shadow"] = soft.clone();
        let unit = icon["viewBox"][2].as_f64().unwrap() / 24.0;
        if k % 3 == 0 {
            icon["stroke"] = json!({"color":dusk,"width":2.0 * unit,"join":"miter","miterLimit":10,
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
