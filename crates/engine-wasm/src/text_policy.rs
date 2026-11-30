//! The viewer's text level-of-detail policy (Task 53 phase 1, debug flag only):
//! `set_text_lod(json)` parses it, [`crate::View::options`] maps it to the encoder's
//! [`fagent_paint_vello::TextLod`]. The default policy is "off": today's images exactly.
use serde::{Deserialize, Serialize};

/// Representation below the greeking threshold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextSmall {
    /// One bar per line (today).
    #[default]
    Bars,
    /// One bar per word (D).
    Words,
}

/// Representation at or above the greeking threshold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextLarge {
    /// One outline per glyph (today).
    #[default]
    Outlines,
    /// Glyphs flattened at the zoom band's ppem and cached (A1).
    BandGlyphs,
    /// One cached path per shaped line (A2).
    LinePaths,
    /// Outlines with the device ppem snapped to `atlasPpemStep` octaves: the native proxy
    /// of B's shape change (vello_cpu has no glyph atlas).
    SnappedOutlines,
}

/// The parsed `set_text_lod` JSON. Every field is optional.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct TextPolicy {
    pub small: TextSmall,
    pub large: TextLarge,
    /// Greeking threshold in device px while the policy applies; the draw uses at least
    /// the view's own threshold ([`crate::View::text_lod`]). Echoed as requested.
    pub below_px: f64,
    /// Decide greeking at the zoom band's scale instead of the exact device scale (C).
    pub band: bool,
    /// Apply only while the camera moves (`set_camera_moving(true)`) (F).
    pub while_moving: bool,
    /// GPU glyph atlas ppem snap step in octaves, 0 = off, else within
    /// [`Self::PPEM_STEP_RANGE`] (B; read by the GPU painter).
    pub atlas_ppem_step: f64,
}

impl Default for TextPolicy {
    fn default() -> Self {
        Self {
            small: TextSmall::Bars,
            large: TextLarge::Outlines,
            below_px: 4.0,
            band: false,
            while_moving: false,
            atlas_ppem_step: 0.0,
        }
    }
}

impl TextPolicy {
    /// Accepted non-zero `atlasPpemStep`, octaves: 1/64 (finer snaps barely share atlas
    /// entries) to 1 (shapes off by up to half an octave).
    pub const PPEM_STEP_RANGE: std::ops::RangeInclusive<f64> = (1.0 / 64.0)..=1.0;

    /// `""` or `"off"` (trimmed) is the default; otherwise a JSON object with the fields
    /// above. Unknown fields, wrong types, negative or non-finite numbers and an
    /// `atlasPpemStep` outside 0 or [`Self::PPEM_STEP_RANGE`] are errors.
    pub fn parse(json: &str) -> Result<Self, String> {
        let json = json.trim();
        if json.is_empty() || json == "off" {
            return Ok(Self::default());
        }
        let policy: Self = serde_json::from_str(json).map_err(|e| format!("textLod: {e}"))?;
        for (name, v) in [
            ("belowPx", policy.below_px),
            ("atlasPpemStep", policy.atlas_ppem_step),
        ] {
            if !(v.is_finite() && v >= 0.0) {
                return Err(format!("textLod: {name} must be a finite number >= 0"));
            }
        }
        let step = policy.atlas_ppem_step;
        if step != 0.0 && !Self::PPEM_STEP_RANGE.contains(&step) {
            return Err("textLod: atlasPpemStep must be 0 (off) or within [1/64, 1]".into());
        }
        Ok(policy)
    }

    /// The default policy: nothing changes.
    pub fn is_off(&self) -> bool {
        *self == Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_contract_fields_and_rejects_bad_input() {
        for off in [
            "",
            " off ",
            "{}",
            r#"{"small":"bars","large":"outlines","belowPx":4}"#,
        ] {
            assert!(TextPolicy::parse(off).unwrap().is_off(), "{off}");
        }
        let p = TextPolicy::parse(
            r#"{"small":"words","large":"bandGlyphs","belowPx":6,"band":true,
                "whileMoving":true,"atlasPpemStep":0.25}"#,
        )
        .unwrap();
        assert_eq!(
            p,
            TextPolicy {
                small: TextSmall::Words,
                large: TextLarge::BandGlyphs,
                below_px: 6.0,
                band: true,
                while_moving: true,
                atlas_ppem_step: 0.25,
            }
        );
        let large = TextPolicy::parse(r#"{"large":"linePaths"}"#).unwrap().large;
        assert_eq!(large, TextLarge::LinePaths);
        let snap = TextPolicy::parse(r#"{"large":"snappedOutlines","atlasPpemStep":0.125}"#);
        assert_eq!(snap.unwrap().large, TextLarge::SnappedOutlines);
        // The step range ends are accepted.
        for step in ["0", "0.015625", "1"] {
            let json = format!(r#"{{"atlasPpemStep":{step}}}"#);
            assert!(TextPolicy::parse(&json).is_ok(), "{step}");
        }
        for bad in [
            "on",
            r#"{"large":"glyphs"}"#,
            r#"{"belowPx":-1}"#,
            r#"{"atlasPpemStep":-0.5}"#,
            r#"{"atlasPpemStep":1e-300}"#,
            r#"{"atlasPpemStep":0.01}"#,
            r#"{"atlasPpemStep":1.5}"#,
            r#"{"atlasPpemStep":1e300}"#,
            r#"{"restMs":100}"#,
            r#"{"band":1}"#,
        ] {
            assert!(TextPolicy::parse(bad).is_err(), "{bad}");
        }
        // Serialized back with the contract's names.
        let json = serde_json::to_value(p).unwrap();
        assert_eq!(json["large"], "bandGlyphs");
        assert_eq!(json["whileMoving"], true);
        assert_eq!(json["atlasPpemStep"], 0.25);
        // Huge thresholds (gesture-only bars) echo as the same number.
        let f = TextPolicy::parse(r#"{"whileMoving":true,"belowPx":1000000000}"#).unwrap();
        let echoed: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&f).unwrap()).unwrap();
        assert_eq!(echoed["belowPx"].as_f64(), Some(1e9));
        assert_eq!(echoed["whileMoving"], true);
    }
}
