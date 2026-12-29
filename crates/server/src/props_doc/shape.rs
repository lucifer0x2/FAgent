//! `skill://fagent/shape.md`: outlines beyond a box with round corners and a plain line, and how a node is
//! turned and repeated.
use super::key_table;

pub(super) const URI: &str = "skill://fagent/shape.md";
pub(super) const NAME: &str = "FAgent corners, dashes and turns";
/// The keys whose rows are here instead of in `props.md`.
pub(super) const KEYS: &[&str] = &["cornerSmoothing", "rotate", "flip", "repeat"];

pub(super) fn render() -> String {
    let mut out = String::from("# Corners, dashes and turns\n\n");
    key_table(&mut out, |key| KEYS.contains(&key));
    out.push_str(CORNERS);
    out.push_str(DASHES);
    out.push_str(TURNS);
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

/// The limits are those of `layout/src/model/turn.rs`.
const TURNS: &str = "\n\
## Turns and copies\n\n\
For every layer but a frame on a page. Layout, `bounds` and `hug` are those of the upright node, so leave \
room for its corners. Children, shadows and effects turn along. In CSS `rotate: 30deg; scale: -1 1` (`x`); an \
exported node is upright and once.\n\n\
`repeat` is `{\"type\":\"linear\",\"count\":5,\"offset\":[24,0]}`, px from one to the next, or \
`{\"type\":\"radial\",\"count\":12,\"center\":[0.5,0.5]}` in parts of the box, once around unless `angle` gives the \
degrees to the next. `count` 2..100 has the node itself. Copies are no nodes: they take no space, have no IDs and are \
under the `rotate`, `opacity`, `mask` and `effects` of the node. In code: a loop.\n\n\
All repeats of a root frame paint at most 2000 nodes more than it has: each node in one counts, and repeats in \
repeats multiply. Nothing in them has a backdrop effect. What blends in a turned or repeated node ends there.\n";

#[cfg(test)]
mod tests {
    #[test]
    fn the_document_has_the_limits_of_a_stroke() {
        let text = super::render();
        let most = fagent_layout::MAX_MITER_LIMIT;
        assert!(text.contains(&format!("`miterLimit` 1..{most}")));
        assert!(text.contains("2, 4, 6 or 8 lengths"));
    }

    #[test]
    fn the_document_has_the_limits_of_a_repeat() {
        let text = super::render();
        let (most, copied) = (fagent_layout::MAX_REPEATS, fagent_layout::MAX_COPIED_NODES);
        assert!(text.contains(&format!("`count` 2..{most}")));
        assert!(text.contains(&format!("at most {copied} nodes more")));
    }
}
