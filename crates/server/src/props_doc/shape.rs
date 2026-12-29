//! `skill://fagent/shape.md`: outlines beyond a box with round corners and a plain line.
use super::key_table;

pub(super) const URI: &str = "skill://fagent/shape.md";
pub(super) const NAME: &str = "FAgent corners and dashes";
/// The keys whose rows are here instead of in `props.md`.
pub(super) const KEYS: &[&str] = &["cornerSmoothing"];

pub(super) fn render() -> String {
    let mut out = String::from("# Corners and dashes\n\n");
    key_table(&mut out, |key| KEYS.contains(&key));
    out.push_str(CORNERS);
    out.push_str(DASHES);
    out
}

/// The numbers for CSS are those of `web/src/preview/cornerShape.ts`.
const CORNERS: &str = "\n\
## Smoothed corners\n\n\
Example: `{\"radius\":24,\"cornerSmoothing\":0.6}`. Where an edge has no room for `radius` × \
(1 + smoothing), the smoothing gives way: a pill or a circle stays one. Clip, strokes and shadows follow the curve.\n\n\
In code: `RoundedRectangle(cornerRadius: 24, style: .continuous)` \
in SwiftUI, always at about 0.6. CSS, within 0.2 px at a radius of 24, plain round corners where a \
browser lacks it: `@supports (corner-shape: squircle)` { `border-radius`: radius × f; `corner-shape: \
superellipse(k)` } with f, k = 1.15, 1.24 for 0.6 and 2, 2.13 for 1.\n\n";

/// The limits are those of `validate/stroke.rs` and `validate/vector.rs`.
const DASHES: &str = "\
## Dashes\n\n\
Of a `stroke`. `dash`: 2, 4, 6 or 8 lengths, on and off in turn. `dashOffset`: where in them it begins, on a box at \
the top left, clockwise. `cap` on a box: `butt` (default), `round`, `square`; `[0.01,6]` `round` is \
dots. `miterLimit` 1..100 (4): vectors. In CSS a border has no such dash: SVG `stroke-dasharray`.\n";

#[cfg(test)]
mod tests {
    #[test]
    fn the_document_has_the_limits_of_a_stroke() {
        let text = super::render();
        let most = fagent_layout::MAX_MITER_LIMIT;
        assert!(text.contains(&format!("`miterLimit` 1..{most}")));
        assert!(text.contains("2, 4, 6 or 8 lengths"));
    }
}
