//! `skill://fagent/shape.md`: outlines beyond a box with round corners.
use super::key_table;

pub(super) const URI: &str = "skill://fagent/shape.md";
pub(super) const NAME: &str = "FAgent smoothed corners";
/// The keys whose rows are here instead of in `props.md`.
pub(super) const KEYS: &[&str] = &["cornerSmoothing"];

pub(super) fn render() -> String {
    let mut out = String::from("# Smoothed corners\n\n");
    key_table(&mut out, |key| KEYS.contains(&key));
    out.push_str(CORNERS);
    out
}

/// The numbers for CSS are those of `web/src/preview/cornerShape.ts`.
const CORNERS: &str = "\n\
Example: `{\"radius\":24,\"cornerSmoothing\":0.6}`. Where an edge has no room for `radius` × \
(1 + smoothing), the smoothing gives way: a pill or a circle stays one. Clip, strokes and shadows follow the curve.\n\n\
In code: `RoundedRectangle(cornerRadius: 24, style: .continuous)` \
in SwiftUI, always at about 0.6. CSS, within 0.2 px at a radius of 24, plain round corners where a \
browser lacks it: `@supports (corner-shape: squircle)` { `border-radius`: radius × f; `corner-shape: \
superellipse(k)` } with f, k = 1.15, 1.24 for 0.6 and 2, 2.13 for 1.\n";
