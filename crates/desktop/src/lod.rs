//! The collapse threshold for this screen: the port of `web/src/engine/lodSetting.ts`. The
//! engine applies its bands, ramp and 0.5 scale gate to it (`fagent_engine_wasm::View::lod`).
use serde::{Deserialize, Serialize};

// `web/src/engine/lodSetting.ts` holds the same constants; a test reads them from there.
const SCREEN_PIXELS: f64 = 5_000.0;
const MIN_PX: f64 = 8.0;
const MAX_PX: f64 = 64.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Preset {
    Detail,
    #[default]
    Balanced,
    Fast,
    /// Always full detail.
    Off,
}

impl Preset {
    pub const ALL: [Self; 4] = [Self::Detail, Self::Balanced, Self::Fast, Self::Off];

    pub fn label(self) -> &'static str {
        match self {
            Self::Detail => "Detail",
            Self::Balanced => "Balanced",
            Self::Fast => "Fast",
            Self::Off => "Off",
        }
    }

    fn factor(self) -> f64 {
        match self {
            Self::Detail => 0.5,
            Self::Balanced => 1.0,
            Self::Fast => 2.0,
            Self::Off => 0.0,
        }
    }
}

/// `View::collapse_below_px` for a screen of `device` pixels; 0 is off.
pub fn collapse_below_px(preset: Preset, device: (u32, u32)) -> f64 {
    let pixels = f64::from(device.0) * f64::from(device.1);
    let auto = (pixels / SCREEN_PIXELS)
        .sqrt()
        .round()
        .clamp(MIN_PX, MAX_PX);
    (auto * preset.factor()).round()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_follow_the_screen_and_the_preset() {
        let balanced = |w, h| collapse_below_px(Preset::Balanced, (w, h));
        // The values `lodSetting.ts` documents.
        assert_eq!(balanced(1920, 1080), 20.0);
        assert_eq!(balanced(2880, 1800), 32.0);
        assert_eq!(balanced(5120, 2880), 54.0);
        assert_eq!(balanced(0, 0), 8.0);
        assert_eq!(balanced(15360, 8640), 64.0);
        let at = |preset| collapse_below_px(preset, (2880, 1800));
        assert_eq!(at(Preset::Detail), 16.0);
        assert_eq!(at(Preset::Fast), 64.0);
        assert_eq!(at(Preset::Off), 0.0);
    }

    #[test]
    fn constants_match_the_web_viewer() {
        let source = include_str!("../../../web/src/engine/lodSetting.ts");
        for (name, value) in [
            ("LOD_SCREEN_PIXELS", SCREEN_PIXELS),
            ("LOD_MIN_PX", MIN_PX),
            ("LOD_MAX_PX", MAX_PX),
        ] {
            let line = source
                .lines()
                .find_map(|line| line.strip_prefix(&format!("export const {name} = ")))
                .unwrap_or_else(|| panic!("{name}"));
            let web: f64 = line.trim_end_matches(';').replace('_', "").parse().unwrap();
            assert_eq!(web, value, "{name}");
        }
        for (preset, name) in [
            (Preset::Detail, "detail"),
            (Preset::Balanced, "balanced"),
            (Preset::Fast, "fast"),
            (Preset::Off, "off"),
        ] {
            let entry = format!(
                "{{ value: \"{name}\", label: \"{}\", factor: {}",
                preset.label(),
                preset.factor()
            );
            assert!(source.contains(&entry), "{entry}");
        }
    }
}
