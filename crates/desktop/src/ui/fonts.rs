//! UI fonts: Lato in two weights, with the bundled Noto Sans for what Lato lacks, and the icon
//! subset of Material Symbols. Never a system font.
use egui::{FontData, FontDefinitions, FontFamily, FontId};
use std::sync::Arc;

const FONTS: [(&str, &[u8]); 5] = [
    (
        "Lato",
        include_bytes!("../../../../fixtures/fonts/Lato-Regular.ttf"),
    ),
    (
        "Lato Bold",
        include_bytes!("../../../../fixtures/fonts/Lato-Bold.ttf"),
    ),
    (
        "Noto Sans",
        include_bytes!("../../../../renderer/fonts/NotoSans.ttf"),
    ),
    (
        "Material Symbols",
        include_bytes!("../../assets/icons/MaterialSymbolsOutlined-shell.ttf"),
    ),
    // `search` and `sort`, which the first subset does not have.
    (
        "Material Symbols 2",
        include_bytes!("../../assets/icons/MaterialSymbolsOutlined-library.ttf"),
    ),
];

const BOLD: &str = "bold";
const ICONS: &str = "icons";

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}

pub fn definitions() -> FontDefinitions {
    let mut defs = FontDefinitions::empty();
    for (name, bytes) in FONTS {
        defs.font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    for (family, fonts) in [
        (FontFamily::Proportional, ["Lato", "Noto Sans"]),
        (FontFamily::Monospace, ["Lato", "Noto Sans"]),
        (FontFamily::Name(BOLD.into()), ["Lato Bold", "Noto Sans"]),
        (
            FontFamily::Name(ICONS.into()),
            ["Material Symbols", "Material Symbols 2"],
        ),
    ] {
        defs.families
            .insert(family, fonts.map(String::from).to_vec());
    }
    defs
}

#[cfg(test)]
mod tests {
    use super::super::icons::Icon;
    use egui::epaint::text::{Fonts, TextOptions};

    /// The kinds of text the app shows, and every icon.
    #[test]
    fn ui_text_and_icons_have_glyphs() {
        let mut fonts = Fonts::new(TextOptions::default(), super::definitions());
        let samples = [
            "All projects · Pages Layers Inspect 100% 12.5% 0% #FAFBF6",
            "Local SQLite MCP on 127.0.0.1:3847 wgpu Metal r128",
            "Reconnecting… Loading 3 of 229 × “Quoted” ••••",
            "tiếng Việt Đường phố ơ ư ă â ê ô ỹ ậ ữ",
        ];
        for id in [egui::FontId::proportional(14.0), super::bold(14.0)] {
            for s in samples {
                assert!(fonts.has_glyphs(&id, s), "missing glyph in {s:?}");
            }
        }
        for icon in Icon::ALL {
            let s = icon.glyph().to_string();
            assert!(fonts.has_glyphs(&super::icons(16.0), &s), "{icon:?}");
        }
    }
}
