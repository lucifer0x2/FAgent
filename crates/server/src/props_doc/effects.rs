//! `skill://fagent/effects.md`: the paints beyond a solid color, the limits of shadow layers, and
//! the place for every effect a node can have. The kinds come from the validator's tables, so they
//! are the ones a commit accepts.
use super::key_table;
use fagent_storage::{EFFECTS, PAINTS};
use std::fmt::Write;

pub(super) const URI: &str = "skill://fagent/effects.md";
pub(super) const NAME: &str = "FAgent paints and effects";
/// The keys whose rows are here instead of in `props.md`.
pub(super) const KEYS: &[&str] = &["effects", "blendMode", "mask", "isMask", "adjust"];

pub(super) fn render() -> String {
    let mut out = String::from(
        "# Paints and effects\n\n\
         A server that exports with Chromium, and `?renderer=canvas2d`, draw a bottom fill that is a \
         color, a `linear` with `angle` or a `radial` without, and nothing else here \
         (`CANVAS_NOT_DRAWN`).\n\n\
         ## Paints\n\n\
         A `fill`, or the `color` of a `stroke`, that is no solid color is an object with a `type`, over \
         the node's box:\n\n\
         | Type | Keys |\n| --- | --- |\n",
    );
    for spec in PAINTS {
        writeln!(out, "| `{}` | {} |", spec.kind, spec.value).unwrap();
    }
    out.push_str(REST);
    key_table(&mut out, |key| KEYS.contains(&key));
    out.push_str(BLENDING);
    out.push_str("\n| Type of effect | Of |\n| --- | --- |\n");
    for spec in EFFECTS {
        writeln!(out, "| `{}` | {} |", spec.kind, spec.value).unwrap();
    }
    out.push_str(EFFECT_NOTES);
    out
}

const REST: &str = "\n\
`stops`: 2..16 `[position, color]`, 0..1 in order and hex or `{\"tokenId\"}`.\n\n\
Each takes `opacity`. `fill`, not of a text, may be a list of up to 8 paints and colors, bottom first, \
each with a `blendMode`.\n\n\
In CSS: `conic` is `conic-gradient(from <angle>deg at <center>, …)`; `image` is \
`background-image` with `background-size` `cover`, `contain`, `100% 100%` (`fit`) or the \
image's size × `scale` (`tile`); a `linear` with `from`, a `radial` with `angle` and `diamond` need an SVG; \
a painted stroke is a masked `::before`; for `noise`, `pattern` and `mesh` export the node.\n\n\
SVG files draw a `conic` in 64 steps (`SVG_PAINT_APPROXIMATED`).\n\n\
## Shadow layers\n\n\
`x`, `y` -10000..10000 and `spread` -1000..1000 take number tokens, `blur` 0..1000 dimension \
tokens, `color` a hex, color token or solid fill style. `showBehind: true`: also seen \
through a translucent box. On text and vectors 0..4 layers of the glyphs or paths, no `spread` or `inset`; \
CSS `text-shadow` or `drop-shadow(x y b)`, b half of `blur`.\n\n\
## Text\n\n\
`fill` is one paint over the box. `stroke` is one outline: one `width`, `color` or paint, no \
`dash`; `align` `outside` (default) is under the glyphs, `center` and `inside` over them. In CSS \
`background-clip: text` and `color: transparent`; `-webkit-text-stroke` of twice the `width` with \
`paint-order: stroke` (`center`: once, without); with both, outline a copy below.\n\n\
## Effects\n\n";

/// What a group is: `paint-vello/src/blend.rs`.
const BLENDING: &str = "\n\
A node with a `blendMode`, as one picture, meets what its group painted before it. Groups: the root, nodes with \
a mode, a `mask`, `opacity` below 1 or an effect on the layer, and masked siblings; not what only clips. In code: \
`isolation: isolate` on the root.\n\n\
The end of a list fades with `{\"mask\":{\"type\":\"linear\",\"stops\":[[0.8,\"#000\"],[1,\"#0000\"]]}}`, \
CSS `mask-image`. For an adjusted image export its node.\n";

const EFFECT_NOTES: &str = "\n\
Applied in list order, one of each type. A blur's `radius` is that of CSS `blur()`: half of \
what Figma shows. The list of a state or an override replaces it.\n\n\
Frosted bar: `{\"fill\":\"#ffffffb3\",\"effects\":[{\"type\":\"backdrop-blur\",\"radius\":20}]}`, after its \
siblings: it blurs what its group painted before it; `\"radius\":[20,0]` lets a list fade in under a header. \
`{\"type\":\"glass\"}` needs no fill; on an even ground add a `shadow`. At most 32 backdrops per root frame \
(`EFFECT_LIMIT`), one per box; an opaque fill hides them (`EFFECT_HIDDEN`).\n\n\
In code: `filter: blur()`, `backdrop-filter: blur()`. One that grows: 5 layers, each twice as blurred as the \
last, behind a `mask-image: linear-gradient()`. `glass`: `backdrop-filter: blur(3px)` and \
`box-shadow: inset 1px 1px 1px #fff8, inset -1px -1px 1px #fff5`; CSS does not bend the edge. \
`texture`: `feTurbulence` (`fractalNoise`, \
`baseFrequency` 0.5 / size, 3 octaves), `feDisplacementMap` (`scale` 2 × radius, channels R, G) in sRGB; \
others: export the node. \
SVG files have an even blur and texture alone (`SVG_EFFECT_NOT_EXPORTED`).\n";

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
        assert!(text.contains(&format!("0..{} layers", fagent_layout::MAX_TEXT_SHADOWS)));
        assert!(text.contains("`outside` (default)"));
    }
}
