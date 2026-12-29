//! `skill://fagent/type.md`: what a text can look like beyond a font, a size and a color.
use super::key_table;

pub(super) const URI: &str = "skill://fagent/type.md";
pub(super) const NAME: &str = "FAgent setting of text";
/// The keys whose rows are here instead of in `props.md`.
pub(super) const KEYS: &[&str] = &["fontFeatures", "fontVariations"];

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
Numbers here take tokens; overrides change it key by key.\n\n\
In CSS: `font-feature-settings: \"tnum\" 1`, `font-variation-settings: \"wdth\" 85`, `text-decoration: \
underline wavy <color> <thickness>`, `text-underline-offset`, `text-decoration-skip-ink: none`. \
Chromium exports only have a solid line (`TEXT_FEATURES_UNAVAILABLE`, `CANVAS_NOT_DRAWN`).\n";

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
        ];
        for code in codes {
            assert!(text.contains(code), "{code}");
        }
    }
}
