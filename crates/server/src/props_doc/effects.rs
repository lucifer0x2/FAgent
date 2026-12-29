//! `skill://fagent/effects.md`: the paints beyond a solid color, the limits of shadow layers, and
//! the place for every effect a node can have. The kinds come from the validator's tables, so they
//! are the ones a commit accepts.
use super::key_table;
use fagent_storage::{EFFECTS, PAINTS};
use std::fmt::Write;

pub(super) const URI: &str = "skill://fagent/effects.md";
pub(super) const NAME: &str = "FAgent paints and effects";
/// The keys whose rows are here instead of in `props.md`.
pub(super) const KEYS: &[&str] = &[
    "fontFeatures",
    "fontVariations",
    "cornerSmoothing",
    "effects",
];
/// Of those, what sets a text.
const TEXT: &[&str] = &["fontFeatures", "fontVariations"];

pub(super) fn render() -> String {
    let mut out = String::from(
        "# Paints and effects\n\n\
         ## Paints\n\n\
         A `fill` that is no solid color is an object with a `type`, and so is the `color` of a \
         `stroke` on a box or a text; it runs over the node's box, on text too:\n\n\
         | Type | Keys |\n| --- | --- |\n",
    );
    for spec in PAINTS {
        writeln!(out, "| `{}` | {} |", spec.kind, spec.value).unwrap();
    }
    out.push_str(REST);
    key_table(&mut out, |key| TEXT.contains(&key));
    out.push_str(SETTINGS);
    key_table(&mut out, |key| KEYS.contains(&key) && !TEXT.contains(&key));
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
In CSS: `conic` is `conic-gradient(from <angle>deg at <center>, …)`; `image` is \
`background-image` with `background-size` `cover`, `contain`, `100% 100%` (`fit`) or the \
image's size × `scale` (`tile`, repeated); a `radial` with `angle` and `diamond` need an SVG.\n\n\
`radial` with `angle`, `linear` with `from`, `conic`, `diamond` and `image` are left out by \
Chromium exports (`CANVAS_NOT_DRAWN`). SVG files draw a `conic` in 64 steps \
(`SVG_PAINT_APPROXIMATED`).\n\n\
## Shadow layers\n\n\
`x`, `y` -10000..10000 and `spread` -1000..1000 take number tokens, `blur` 0..1000 dimension \
tokens, `color` a solid hex, color token or solid fill style.\n\n\
## Text\n\n\
- `stroke` outlines the glyphs: one, with one `width` and one `color` or paint, no `dash`. `align` \
`outside` (default) is under the glyphs, `center` and `inside` over them.\n\
- `shadow` follows the glyphs and their outline: 0..4 layers without `spread` and `inset`.\n\n\
In CSS: a paint is `background-clip: text` with a transparent `color`; `outside` is \
`-webkit-text-stroke` of twice the width with `paint-order: stroke`; `shadow` is `text-shadow`. A \
painted stroke of a box is a masked `::before`. Chromium exports leave text with a paint, its \
outline and its shadow out and draw the stroke of a box in its mean color (`CANVAS_NOT_DRAWN`).\n\n\
### Features, axes and underlines\n\n";

/// The styles and limits are those of `validate/text_look.rs`.
const SETTINGS: &str = "\n\
An axis the font lacks fails (`FONT_AXIS_MISSING`), a feature it lacks changes nothing.\n\n\
`textDecoration` as `{line, style?, thickness?, offset?, color?, skipInk?}`: `style` solid (default), \
double, dotted, dashed, wavy; `thickness` 0..1000 px (default `fontSize` / 10); `offset` ±1000 px, \
baseline to top of an underline; `color` as in a shadow; `skipInk: true` makes room for letters. \
Numbers here take tokens; overrides change it key by key.\n\n\
In CSS: `font-feature-settings: \"tnum\" 1`, `font-variation-settings: \"wdth\" 85`, `text-decoration: \
underline wavy <color> <thickness>`, `text-underline-offset`, `text-decoration-skip-ink: none`. \
Chromium exports only have a solid line (`TEXT_FEATURES_UNAVAILABLE`, `CANVAS_NOT_DRAWN`).\n\n\
## Effects\n\n";

/// The numbers for CSS are those of `web/src/preview/cornerShape.ts`.
const CORNERS: &str = "\n\
### Smoothed corners\n\n\
Example: `{\"radius\":24,\"cornerSmoothing\":0.6}`. A corner then takes `radius` × (1 + smoothing) of each \
edge. Where an edge is shorter, the smoothing gives way before the radius does: a pill or a circle \
stays one. Fill, clip, image, strokes and shadows follow the curve. A state or an override may set it. \
A server that renders with Chromium draws round corners (`CANVAS_NOT_DRAWN`).\n\n\
In code: iOS calls it a continuous corner, `RoundedRectangle(cornerRadius: 24, style: .continuous)` \
in SwiftUI, always at about 0.6. CSS, within 0.2 px at a radius of 24, plain round corners where a \
browser lacks it: `@supports (corner-shape: squircle)` { `border-radius`: radius × f; `corner-shape: \
superellipse(k)` } with f, k = 1.15, 1.24 for 0.6 and 2, 2.13 for 1.\n";

const EFFECT_NOTES: &str = "\n\
`radius` is px or a dimension token, the number of CSS `blur()`: half of what Figma shows. A \
state's or an override's list replaces the resting one.\n\n\
Glass bar: `{\"fill\":\"#ffffffb3\",\"effects\":[{\"type\":\"backdrop-blur\",\"radius\":20}]}`, after its \
siblings, so that it lies over them. What is behind it is what the frame painted before it; in a \
layer with `opacity` below 1 or a `blur`, only what that layer painted. At most 32 backdrops per \
root frame (`EFFECT_LIMIT`); an opaque fill hides them (`EFFECT_HIDDEN`).\n\n\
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
        // What the catalog's rows send a reader here for.
        assert!(text.contains(&format!("0..{} layers", fagent_layout::MAX_TEXT_SHADOWS)));
        assert!(text.contains("`outside` (default)"));
        assert!(text.contains(&format!("0..{} px", fagent_layout::MAX_DECORATION)));
        for code in ["FONT_AXIS_MISSING", "TEXT_FEATURES_UNAVAILABLE"] {
            assert!(text.contains(code), "{code}");
        }
    }
}
