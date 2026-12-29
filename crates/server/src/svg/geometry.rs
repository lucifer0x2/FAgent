//! Four-corner geometry with CSS's common overlap reduction factor: circular, or smoothed by the
//! curve that the painters draw ([`Corners`]).
use super::{
    markup::{color, num, rect},
    Bounds,
};
use fagent_vector::{
    kurbo::{BezPath, PathEl, Rect, Size},
    Corners,
};
use serde::Deserialize;
use std::fmt::Write;

/// The fields of a scene node that say how its corners are cut.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Radius {
    #[serde(default)]
    radius: Sides,
    #[serde(default)]
    corner_smoothing: f64,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(untagged)]
enum Sides {
    Scalar(f64),
    Corners([f64; 4]),
}
impl Default for Sides {
    fn default() -> Self {
        Self::Scalar(0.0)
    }
}
impl Radius {
    pub(super) fn each(self) -> [f64; 4] {
        match self.radius {
            Sides::Scalar(v) => [v; 4],
            Sides::Corners(r) => r,
        }
    }

    /// The outline of `b`, when one of its corners is smoothed.
    fn smooth(self, b: Bounds) -> Option<BezPath> {
        if self.corner_smoothing <= 0.0 {
            return None;
        }
        let size = Size::new(b.width, b.height);
        let corners = Corners::new(size, self.each(), self.corner_smoothing);
        let smooth = corners.is_smooth();
        smooth.then(|| corners.path(Rect::from_origin_size((b.x, b.y), size)))
    }
}
pub(super) fn shape(b: Bounds, radius: Radius, paint: Option<(&str, f64)>) -> String {
    let painted = |path: &str| {
        let paint = paint.map_or(String::new(), |(p, a)| color(p, a));
        format!("<path d=\"{path}\"{paint}/>")
    };
    if let Some(outline) = radius.smooth(b) {
        return painted(&path_data(&outline));
    }
    let r = radius.each();
    if r.iter().all(|v| *v == r[0]) {
        return rect(b, r[0], paint);
    }
    let [a, c, d, e] = r;
    let ratio = |v: f64, s: f64| if s > 0.0 { v / s } else { 1.0 };
    let f = 1.0_f64
        .min(ratio(b.width, a + c))
        .min(ratio(b.width, d + e))
        .min(ratio(b.height, a + e))
        .min(ratio(b.height, c + d))
        .max(0.0);
    let [tl, tr, br, bl] = r.map(|v| v * f);
    let (x, y, w, h) = (b.x, b.y, b.width, b.height);
    let n = num;
    let path=format!("M {} {} H {} A {} {} 0 0 1 {} {} V {} A {} {} 0 0 1 {} {} H {} A {} {} 0 0 1 {} {} V {} A {} {} 0 0 1 {} {} Z",
        n(x+tl),n(y),n(x+w-tr),n(tr),n(tr),n(x+w),n(y+tr),n(y+h-br),n(br),n(br),n(x+w-br),n(y+h),n(x+bl),n(bl),n(bl),n(x),n(y+h-bl),n(y+tl),n(tl),n(tl),n(x+tl),n(y));
    painted(&path)
}

/// As `d` of a `<path>`, with the numbers that the rest of the file has.
fn path_data(path: &BezPath) -> String {
    let mut out = String::new();
    for element in path.elements() {
        let (command, points) = match *element {
            PathEl::MoveTo(p) => ('M', vec![p]),
            PathEl::LineTo(p) => ('L', vec![p]),
            PathEl::QuadTo(a, p) => ('Q', vec![a, p]),
            PathEl::CurveTo(a, b, p) => ('C', vec![a, b, p]),
            PathEl::ClosePath => ('Z', Vec::new()),
        };
        out.push(command);
        for (i, p) in points.into_iter().enumerate() {
            let space = if i > 0 { " " } else { "" };
            let _ = write!(out, "{space}{} {}", num(p.x), num(p.y));
        }
    }
    out
}
