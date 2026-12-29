//! What SVG has no word for and is written as path data: the path under a text where it is in the picture.
use super::markup::exact;
use fagent_vector::kurbo::{BezPath, PathEl, Point};

/// Numbers have so many steps along the longest side of what they are in.
const STEPS: f64 = 1e5;

/// `path` as path data, for something `longest` units long.
pub(super) fn data(path: &BezPath, longest: f64) -> String {
    let step = 10.0_f64.powf((longest / STEPS).log10().floor());
    let mut out = String::new();
    let mut add = |letter: char, points: &[Point]| {
        out.push(letter);
        let numbers = points.iter().flat_map(|p| [p.x, p.y]);
        for (i, number) in numbers.enumerate() {
            let number = exact((number / step).round() * step);
            if i > 0 && !number.starts_with('-') {
                out.push(' ');
            }
            out.push_str(&number);
        }
    };
    for element in path.elements() {
        match *element {
            PathEl::MoveTo(a) => add('M', &[a]),
            PathEl::LineTo(a) => add('L', &[a]),
            PathEl::QuadTo(a, b) => add('Q', &[a, b]),
            PathEl::CurveTo(a, b, c) => add('C', &[a, b, c]),
            PathEl::ClosePath => add('Z', &[]),
        }
    }
    out
}
