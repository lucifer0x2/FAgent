//! `skill://fagent/shape.md`: outlines beyond a box with round corners and a plain line, shapes joined from
//! others, and how a node is turned and repeated.
use super::key_table;

pub(super) const URI: &str = "skill://fagent/shape.md";
pub(super) const NAME: &str = "FAgent corners, dashes, joined shapes and turns";
/// The keys whose rows are here instead of in `props.md`.
pub(super) const KEYS: &[&str] = &["cornerSmoothing", "rotate", "flip", "repeat"];

pub(super) fn render() -> String {
    let mut out = String::from("# Corners, dashes, joined shapes and turns\n\n");
    key_table(&mut out, |key| KEYS.contains(&key));
    out.push_str(CORNERS);
    out.push_str(DASHES);
    out.push_str(VECTORS);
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
superellipse(k)` } with f, k = 1.15, 1.24 for 0.6 and 2, 2.13 for 1. That is where the smoothing has its \
room; with less it goes toward plain `border-radius`, which is what a pill takes.\n\n";

/// The limits are those of `validate/stroke.rs` and `validate/vector.rs`.
const DASHES: &str = "\
## Dashes\n\n\
Of a `stroke`. `dash`: 2, 4, 6 or 8 lengths, on and off in turn. `dashOffset`: where in them it begins, on a box at \
the top left, clockwise. `cap` on a box: `butt` (default), `round`, `square`; `[0.01,6]` `round` is \
dots. `miterLimit` 1..100 (4): vectors. In CSS a border has no such dash: SVG `stroke-dasharray`.\n";

/// What is refused is in `validate/vector.rs`.
const VECTORS: &str = "\n\
## Joined shapes\n\n\
`op` on an entry of a vector's `path`: `union`, `subtract`, `intersect` or `exclude`, with what the \
entries before it cover; none on the first. It makes all entries one shape: the vector's `fill` \
paints it, `shadow` follows it, entries take no paint. A ring: `{\"path\":[{\"d\":\"M12 2a10 10 0 1 0 0 20 \
10 10 0 1 0 0-20z\"},{\"d\":\"M8 8h8v8H8z\",\"op\":\"subtract\"}],\"fill\":\"#111\"}`. It takes no `stroke`: \
draw its outline as one path without `op` and stroke that. In code: the exported SVG file, one path \
where a fill rule does the same, else a `<mask>`.\n\n\
## Tapered strokes\n\n\
`taper: [start, end]` of a vector's `stroke`: the shares of `width`, 0..1, where each subpath begins \
and ends; `[1,0]` runs out to a point, `[1,1]` is even. Not with `dash`. CSS and SVG have none: \
export the vector as SVG, which has the outline as a path.\n";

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

    /// The example of a ring is one that a commit takes, and a hole.
    #[test]
    fn the_ring_is_a_disc_with_a_hole() {
        let text = super::render();
        let start = text.find("{\"path\"").unwrap();
        let end = start + text[start..].find('`').unwrap();
        let ring: serde_json::Value = serde_json::from_str(&text[start..end]).unwrap();
        let ring: fagent_layout::Props = serde_json::from_value(ring).unwrap();
        let Some(fagent_layout::PathProp::Many(parts)) = ring.path else {
            panic!("a list");
        };
        let paths: Vec<_> = parts
            .iter()
            .map(|part| fagent_vector::scan(&part.d).unwrap().outline)
            .collect();
        let shapes = parts
            .iter()
            .zip(&paths)
            .map(|(part, path)| fagent_vector::Joined {
                path,
                even_odd: false,
                op: part.op.unwrap_or_default().into(),
            });
        let mut left = fagent_vector::limits::MAX_SCENE_AREA;
        let area = fagent_vector::join::covered(&shapes.collect::<Vec<_>>(), &mut left);
        assert!(
            (area - (std::f64::consts::PI * 100.0 - 64.0)).abs() < 5.0,
            "{area}"
        );
    }
}
