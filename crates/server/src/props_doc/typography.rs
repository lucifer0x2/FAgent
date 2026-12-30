//! `skill://fagent/type.md`: what a text can look like beyond a font, a size and a color.
use super::key_table;

pub(super) const URI: &str = "skill://fagent/type.md";
pub(super) const NAME: &str = "FAgent looks and setting of text";
/// The keys whose rows are here instead of in `props.md`.
pub(super) const KEYS: &[&str] = &["fontFeatures", "fontVariations", "textPath"];

pub(super) fn render() -> String {
    let mut out = String::from(LOOKS);
    key_table(&mut out, |key| KEYS.contains(&key));
    out.push_str(SETTINGS);
    out
}

const LOOKS: &str = "\
# Looks and setting of text\n\n\
## Paints, outlines and shadows\n\n\
- `fill` takes every paint of effects.md, over its box.\n\
- `stroke` is one outline of the glyphs: one `width`, `color` or paint, no `dash`. `align` \
`outside` (default) is under the glyphs, `center` and `inside` over them.\n\
- `shadow` follows the glyphs and their outline: 0..4 layers, no `spread` or `inset`.\n\n\
CSS: a paint is `background-clip: text` with `color: transparent`; `outside` is \
`-webkit-text-stroke` of twice the width, `paint-order: stroke` (`center`: once, without); both: outline a copy \
below; `shadow` is `text-shadow`. \
Chromium PNGs lack painted texts, outlines and shadows (`CANVAS_NOT_DRAWN`).\n\n\
## Features, axes and underlines\n\n";

/// The styles and limits are those of `validate/text_look.rs`.
const SETTINGS: &str = "\n\
An axis the font lacks fails (`FONT_AXIS_MISSING`), a missing feature changes nothing.\n\n\
`textDecoration` as `{line, style?, thickness?, offset?, color?, skipInk?}`: `style` solid (default), \
double, dotted, dashed, wavy; `thickness` 0..1000 px or dimension token (default `fontSize` / 10); `offset` \
±1000 px, baseline to top of an underline; `color` as in a shadow; `skipInk: true` makes room for letters. \
`offset`, features and axes take number tokens. An override or merge patch with `line` replaces the \
decoration, one without changes it key by key (a text style's can only be replaced).\n\n\
CSS: `font-feature-settings: \"tnum\" 1`, `font-variation-settings: \"wdth\" 85`, `text-decoration: \
underline wavy <color> <thickness>`, `text-underline-offset`, `text-decoration-skip-ink: none` (`auto` \
for `skipInk`). A Chromium server's PNGs have a solid line (`CANVAS_NOT_DRAWN`), exports and \
preview no features or axes (`TEXT_FEATURES_UNAVAILABLE`).\n\n\
## Text along a path\n\n\
`{\"width\":200,\"height\":100,\"textAlign\":\"center\",\"textPath\":{\"path\":\"M20 100A80 80 0 0 1 180 100\"}}` \
is one line, its baseline on the path, letters above it from left to right. Leave them room in the \
box, here 20 px: frames cut what sticks out. `start` 0..1 leaves that \
share free, `textAlign` places the text on the rest. Letters beyond are not drawn \
(`TEXT_PATH_TOO_SHORT`). `inspect_layout` measures a straight line; its `textPath` has the \
`offset` px where that begins, and the `bounds` of the path in the box. No line breaks, \
`maxLines`, `textOverflow` or `textDecoration`. Code: SVG `<textPath>`; Chromium PNGs have it straight.\n";

#[cfg(test)]
mod tests {
    /// What the catalog's rows send a reader here for, and the codes.
    #[test]
    fn the_document_has_the_limits_and_what_is_left_out() {
        let text = super::render();
        assert!(text.contains(&format!("0..{} layers", fagent_layout::MAX_TEXT_SHADOWS)));
        assert!(text.contains("`outside` (default)"));
        assert!(text.contains(&format!("0..{} px", fagent_layout::MAX_DECORATION)));
        let codes = [
            "FONT_AXIS_MISSING",
            "TEXT_FEATURES_UNAVAILABLE",
            "CANVAS_NOT_DRAWN",
            "TEXT_PATH_TOO_SHORT",
        ];
        for code in codes {
            assert!(text.contains(code), "{code}");
        }
    }
}
