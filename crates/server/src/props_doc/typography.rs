//! `skill://fagent/type.md`: what a text can look like beyond a font, a size and a color.
use super::key_table;

pub(super) const URI: &str = "skill://fagent/type.md";
pub(super) const NAME: &str = "FAgent setting of text";
/// The keys whose rows are here instead of in `props.md`.
pub(super) const KEYS: &[&str] = &["fontFeatures", "fontVariations", "textPath"];

pub(super) fn render() -> String {
    let mut out = String::from("# Setting of text\n\n## Features, axes and underlines\n\n");
    key_table(&mut out, |key| KEYS.contains(&key));
    out.push_str(SETTINGS);
    out
}

/// The styles and limits are those of `validate/text_look.rs`.
const SETTINGS: &str = "\n\
An axis the font lacks fails (`FONT_AXIS_MISSING`), a feature it lacks changes nothing.\n\n\
`textDecoration` as `{line, style?, thickness?, offset?, color?, skipInk?}`: `style` solid (default), \
double, dotted, dashed, wavy; `thickness` 0..1000 px (default `fontSize` / 10); `offset` ±1000 px, \
baseline to top of an underline; `color` as in a shadow; `skipInk: true` makes room for letters. \
`thickness` takes a dimension token, `offset`, features and axes number tokens. An override \
or a merge patch with a `line` replaces the decoration that is there, one without changes it key by key (that \
of a text style can only be replaced).\n\n\
In CSS: `font-feature-settings: \"tnum\" 1`, `font-variation-settings: \"wdth\" 85`, `text-decoration: \
underline wavy <color> <thickness>`, `text-underline-offset`, `text-decoration-skip-ink: none`, or `auto` \
for `skipInk: true`. On a Chromium server a PNG has only a solid line (`CANVAS_NOT_DRAWN`), and exports and \
preview have no features and no axes (`TEXT_FEATURES_UNAVAILABLE`).\n\n\
## Text along a path\n\n\
`{\"width\":200,\"height\":100,\"textAlign\":\"center\",\"textPath\":{\"path\":\"M20 100A80 80 0 0 1 180 100\"}}` \
is one line, its baseline on the path; from left to right the letters stand above it. Leave them that room in the \
box, here 20 px: a frame around it cuts what sticks out, and no warning says so. `start` 0..1 leaves that \
share of the path free, `textAlign` places the text on the rest. Letters beyond the end are not drawn \
(`TEXT_PATH_TOO_SHORT`). `inspect_layout` measures its line as a straight one, and `textPath` beside that \
says where it is: `offset` px along the path to its beginning, `bounds` of the path in the box. Not with line breaks, `maxLines`, `textOverflow` or `textDecoration`. In code: SVG \
`<textPath>`; Chromium exports have it straight.\n";

#[cfg(test)]
mod tests {
    /// What the catalog's rows send a reader here for, and the codes.
    #[test]
    fn the_document_has_the_limits_and_what_is_left_out() {
        let text = super::render();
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
