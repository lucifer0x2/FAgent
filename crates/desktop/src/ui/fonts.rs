//! UI fonts for egui. egui 0.37 bundles no font unless its `default_fonts` feature is on
//! (`FontDefinitions::default()` is then `empty()`), so every UI glyph drew as a tofu box.
//! The UI uses the repository's bundled Noto Sans (`renderer/fonts`, OFL, Latin with
//! Vietnamese diacritics), never a system font, for both the proportional and the
//! monospace family.
use egui::{FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

const NOTO_SANS: &[u8] = include_bytes!("../../../../renderer/fonts/NotoSans.ttf");
const NAME: &str = "FAgent Noto Sans";

pub fn definitions() -> FontDefinitions {
    let mut defs = FontDefinitions::empty();
    defs.font_data
        .insert(NAME.into(), Arc::new(FontData::from_static(NOTO_SANS)));
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        defs.families.insert(family, vec![NAME.into()]);
    }
    defs
}

#[cfg(test)]
mod tests {
    use egui::epaint::text::{Fonts, TextOptions};
    use egui::{FontFamily, FontId};

    /// The kinds of text the app shows: labels, the bottom bar, and Vietnamese names.
    #[test]
    fn ui_text_has_glyphs() {
        let mut fonts = Fonts::new(TextOptions::default(), super::definitions());
        let samples = [
            "Projects Pages Frames Inspect Settings Fit 100% 12.5%",
            "Local · SQLite · MCP On 127.0.0.1:3847 · wgpu Metal",
            "Reconnecting… Loading 3 of 229 ×",
            "tiếng Việt Đường phố ơ ư ă â ê ô ỹ ậ ữ",
        ];
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let id = FontId::new(14.0, family);
            for s in samples {
                assert!(fonts.has_glyphs(&id, s), "missing glyph in {s:?}");
            }
        }
    }
}
