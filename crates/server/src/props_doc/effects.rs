//! `skill://fagent/effects.md`: the paints beyond a solid color, the limits of shadow layers, and
//! the place for every effect a node can have. The kinds come from the validator's tables, so they
//! are the ones a commit accepts.
use super::key_table;
use fagent_storage::{EFFECTS, PAINTS};
use std::fmt::Write;

pub(super) const URI: &str = "skill://fagent/effects.md";
pub(super) const NAME: &str = "FAgent paints and effects";
/// The keys whose rows are here instead of in `props.md`.
pub(super) const KEYS: &[&str] = &["cornerSmoothing", "effects", "blendMode"];

pub(super) fn render() -> String {
    let mut out = String::from(
        "# Paints and effects\n\n\
         ## Paints\n\n\
         A `fill` that is no solid color is an object with a `type`, and so is the `color` of a \
         `stroke`; it runs over the node's box:\n\n\
         | Type | Keys |\n| --- | --- |\n",
    );
    for spec in PAINTS {
        writeln!(out, "| `{}` | {} |", spec.kind, spec.value).unwrap();
    }
    out.push_str(REST);
    key_table(&mut out, |key| KEYS.contains(&key));
    out.push_str(BLENDING);
    out.push_str(CORNERS);
    out.push_str("\n| Type of effect | Of |\n| --- | --- |\n");
    for spec in EFFECTS {
        writeln!(out, "| `{}` | {} |", spec.kind, spec.value).unwrap();
    }
    out.push_str(EFFECT_NOTES);
    out
}

const REST: &str = "\n\
`stops`: 2..16 `[position, color]`, positions 0..1 in order, colors hex or `{\"tokenId\"}`.\n\n\
Each takes `opacity`. `fill`, not of a text, may be a list of up to 8 paints and colors, bottom first, \
each with a `blendMode`.\n\n\
In CSS: `conic` is `conic-gradient(from <angle>deg at <center>, …)`; `image` is \
`background-image` with `background-size` `cover`, `contain`, `100% 100%` (`fit`) or the \
image's size × `scale` (`tile`, repeated); a `radial` with `angle` and `diamond` need an SVG; \
a painted stroke is a masked `::before`.\n\n\
`radial` with `angle`, `linear` with `from`, `conic`, `diamond` and `image` are left out by \
Chromium exports (`CANVAS_NOT_DRAWN`). SVG files draw a `conic` in 64 steps \
(`SVG_PAINT_APPROXIMATED`). Chromium exports draw a painted stroke in its mean color.\n\n\
## Shadow layers\n\n\
`x`, `y` -10000..10000 and `spread` -1000..1000 take number tokens, `blur` 0..1000 dimension \
tokens, `color` a solid hex, color token or solid fill style. `showBehind: true`: also seen \
through a translucent box. On text: type.md. On a vector they follow \
its paths: 0..4 without `spread` and `inset`, seen under them; CSS `drop-shadow(x y b)`, b half of `blur`.\n\n\
## Dashes\n\n\
`dash`: 2, 4, 6 or 8 lengths, on and off in turn. `dashOffset`: where in them it begins, on a box at \
the top left, clockwise. `cap` on a box: `butt` (default), `round`, `square`; `[0.01,6]` `round` is \
dots. `miterLimit` 1..100 (4): vectors. CSS: SVG `stroke-dasharray`.\n\n\
## Effects\n\n";

/// What a group is: `paint-vello/src/blend.rs`.
const BLENDING: &str = "\n\
A node with a `blendMode`, as one picture, meets what its group painted before it. Groups: the root, nodes with \
a mode, `opacity` below 1 or `blur`; not one that only clips. In code: `isolation: isolate` on the \
root. Chromium exports ignore modes and all fills but the bottom one.\n";

/// The numbers for CSS are those of `web/src/preview/cornerShape.ts`.
const CORNERS: &str = "\n\
### Smoothed corners\n\n\
Example: `{\"radius\":24,\"cornerSmoothing\":0.6}`. A corner then takes `radius` × (1 + smoothing) of each \
edge. Where an edge is shorter, the smoothing gives way before the radius does: a pill or a circle \
stays one. Clip, strokes and shadows follow the curve. A server that renders with Chromium draws round corners (`CANVAS_NOT_DRAWN`).\n\n\
In code: `RoundedRectangle(cornerRadius: 24, style: .continuous)` \
in SwiftUI, always at about 0.6. CSS, within 0.2 px at a radius of 24, plain round corners where a \
browser lacks it: `@supports (corner-shape: squircle)` { `border-radius`: radius × f; `corner-shape: \
superellipse(k)` } with f, k = 1.15, 1.24 for 0.6 and 2, 2.13 for 1.\n";

const EFFECT_NOTES: &str = "\n\
`radius` is px or a dimension token, the number of CSS `blur()`: half of what Figma shows. A \
state's or an override's list replaces the resting one.\n\n\
Glass bar: `{\"fill\":\"#ffffffb3\",\"effects\":[{\"type\":\"backdrop-blur\",\"radius\":20}]}`, after its \
siblings, so that it lies over them; it blurs what its group painted before it. At most 32 \
backdrops per root frame (`EFFECT_LIMIT`); an opaque fill hides them (`EFFECT_HIDDEN`).\n\n\
In code: `filter: blur(20px)`, `backdrop-filter: blur(20px)`. SVG files leave `backdrop-blur` out \
(`SVG_EFFECT_NOT_EXPORTED`), `?renderer=canvas2d` and Chromium exports both \
(`CANVAS_NOT_DRAWN`).\n";

#[cfg(test)]
mod tests {
    /// The capabilities only point here, so what a consumer leaves out of a paint is told here.
    #[test]
    fn the_document_names_every_kind_and_what_exports_do_not_draw() {
        let text = super::render();
        for spec in fagent_storage::PAINTS {
            assert!(text.contains(&format!("| `{}` |", spec.kind)));
        }
        for code in ["CANVAS_NOT_DRAWN", "SVG_PAINT_APPROXIMATED"] {
            assert!(text.contains(code), "{code}");
        }
    }
}
