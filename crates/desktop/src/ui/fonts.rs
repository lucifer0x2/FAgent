//! UI fonts: the system's own font where the platform module has one, as the web viewer's CSS
//! asks for, else the bundled Noto Sans, which also has what the system's font lacks; and the
//! icons, a subset of Material Symbols. Designs on the board never use a system font.
use crate::platform;
use egui::{
    epaint::text::{Blob, FontTweak, VariationCoords},
    FontData, FontDefinitions, FontFamily, FontId,
};
use std::sync::Arc;

const NOTO: &[u8] = include_bytes!("../../../../renderer/fonts/NotoSans.ttf");
const SYMBOLS: &[u8] = include_bytes!("../../assets/icons/MaterialSymbolsRounded-filled.ttf");

const BOLD: &str = "bold";
const ICONS: &str = "icons";

/// The weights of the two text families; the web viewer's names and headings are 600 too.
const REGULAR_WEIGHT: f32 = 400.0;
const BOLD_WEIGHT: f32 = 600.0;

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}

pub fn definitions() -> FontDefinitions {
    with_text_font(platform::ui_font())
}

/// `system`: a variable font file with a weight axis.
fn with_text_font(system: Option<Blob>) -> FontDefinitions {
    let mut defs = FontDefinitions::empty();
    let text: Vec<(&str, Blob)> = system
        .map(|font| ("System", font))
        .into_iter()
        .chain([("Noto Sans", Arc::new(NOTO) as Blob)])
        .collect();
    for (families, weight) in [
        (
            &[FontFamily::Proportional, FontFamily::Monospace][..],
            REGULAR_WEIGHT,
        ),
        (&[FontFamily::Name(BOLD.into())][..], BOLD_WEIGHT),
    ] {
        let mut names = Vec::new();
        for (name, font) in &text {
            let name = format!("{name} {weight}");
            // `opsz`: text that names no size of its own is small; the axis starts at 17 pt.
            let coords = VariationCoords::new([("wght", weight), ("opsz", 17.0)]);
            let data = FontData::from_blob(font.clone(), 0).tweak(FontTweak {
                coords,
                ..FontTweak::default()
            });
            defs.font_data.insert(name.clone(), Arc::new(data));
            names.push(name);
        }
        for family in families {
            defs.families.insert(family.clone(), names.clone());
        }
    }
    defs.font_data
        .insert(ICONS.into(), Arc::new(FontData::from_static(SYMBOLS)));
    defs.families
        .insert(FontFamily::Name(ICONS.into()), vec![ICONS.into()]);
    defs
}

#[cfg(test)]
mod tests {
    use super::super::icons::{Icon, Source};
    use egui::{
        epaint::text::{Fonts, TextOptions},
        text::LayoutJob,
        Color32,
    };

    /// The kinds of text the app shows, and every icon.
    #[test]
    fn ui_text_and_icons_have_glyphs() {
        let samples = [
            "All projects · Pages Layers Inspect 100% 12.5% 0% #FAFBF6",
            "Local SQLite MCP on 127.0.0.1:3847 356 MB 1.2 GB r128",
            "Reconnecting… Loading 3 of 229 × “Quoted” ••••",
            "tiếng Việt Đường phố ơ ư ă â ê ô ỹ ậ ữ",
        ];
        for definitions in [super::definitions(), super::with_text_font(None)] {
            let mut fonts = Fonts::new(TextOptions::default(), definitions);
            for id in [egui::FontId::proportional(14.0), super::bold(14.0)] {
                for s in samples {
                    assert!(fonts.has_glyphs(&id, s), "missing glyph in {s:?}");
                }
            }
            for icon in Icon::ALL {
                let Source::Glyph(glyph) = icon.source() else {
                    continue;
                };
                let has = fonts.has_glyphs(&super::icons(16.0), &glyph.to_string());
                assert!(has, "{icon:?}");
            }
        }
    }

    /// The code points are the same in the outlined style: this tells which one is bundled.
    #[test]
    fn icons_are_filled() {
        let mut fonts = Fonts::new(TextOptions::default(), super::definitions());
        let Source::Glyph(glyph) = Icon::Rectangle.source() else {
            panic!("a glyph")
        };
        let text = glyph.into();
        let job = LayoutJob::simple_singleline(text, super::icons(32.0), Color32::WHITE);
        let galley = fonts.with_pixels_per_point(1.0).layout_job(job);
        let place = galley.rows[0].glyphs[0].uv_rect;
        assert!(!place.is_nothing());
        let middle = |axis: usize| usize::from(place.min[axis] + place.max[axis]) / 2;
        assert_eq!(fonts.image()[(middle(0), middle(1))], Color32::WHITE);
    }

    /// In pixels, at the size of a row of the layers.
    #[test]
    fn the_symbol_of_vectors_is_as_large_as_that_of_instances() {
        use super::super::outlines::{self, SHAPES};
        let mut fonts = Fonts::new(TextOptions::default(), super::definitions());
        for pixels in [1.0, 2.0] {
            let Source::Glyph(glyph) = Icon::GridView.source() else {
                panic!("a glyph")
            };
            let font = super::icons(17.0);
            let job = LayoutJob::simple_singleline(glyph.into(), font, Color32::WHITE);
            let galley = fonts.with_pixels_per_point(pixels).layout_job(job);
            let place = galley.rows[0].glyphs[0].uv_rect;
            let glyph = place.max[1] - place.min[1];
            let size = (17.0 * Icon::Shapes.share()).round() * pixels;
            let drawn = outlines::height(&SHAPES, size as u16);
            assert!(glyph.abs_diff(drawn) <= 1, "{glyph} {drawn} at {pixels}");
        }
    }

    /// Widths AppKit's text layout gives this sentence.
    #[cfg(target_os = "macos")]
    #[test]
    fn text_is_as_wide_as_the_system_sets_it() {
        use crate::ui::widgets::{bold, regular};
        let context = egui::Context::default();
        crate::ui::install(&context);
        let text = "Agents on this Mac can connect without running a separate server.";
        let color = egui::Color32::BLACK;
        let mut output = context.run_ui(egui::RawInput::default(), |ui| {
            for (style, expected) in [
                (regular(12.0, color), 377.2),
                (regular(14.0, color), 430.3),
                (bold(14.0, color), 448.0),
                (bold(17.0, color), 527.8),
                (bold(22.0, color), 660.9),
                (bold(28.0, color), 839.8),
            ] {
                let width = crate::ui::widgets::width(ui.painter(), text, &style);
                assert!((width / expected - 1.0).abs() < 0.01, "{width} {expected}");
            }
        });
        // Nothing is painted here.
        output.textures_delta.clear();
    }
}
