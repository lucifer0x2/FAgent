//! Underline and strike-through: as authored, and as a scene has them. The numbers are those of
//! Chromium's `text-decoration`, in scene px.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DecorationStyle {
    Solid,
    Double,
    Dotted,
    Dashed,
    Wavy,
}

/// Authored `textDecoration`: a line alone, or one with a look of its own.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TextDecoration {
    Line(String),
    Look(DecorationLook),
}

/// Colors and numbers are literals here.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DecorationLook {
    pub line: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<DecorationStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness: Option<f32>,
    /// From the baseline to the top of an underline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_ink: Option<bool>,
}

/// Most px an underline may be thick, or away from the baseline.
pub const MAX_DECORATION: f32 = 1000.0;

impl TextDecoration {
    fn look(&self) -> DecorationLook {
        match self {
            Self::Look(look) => look.clone(),
            Self::Line(line) => DecorationLook {
                line: line.clone(),
                ..DecorationLook::default()
            },
        }
    }

    pub(crate) fn valid(&self) -> bool {
        let look = self.look();
        ["none", "underline", "line-through"].contains(&look.line.as_str())
            && (look.thickness).is_none_or(|v| (0.0..=MAX_DECORATION).contains(&v))
            && (look.offset).is_none_or(|v| v.abs() <= MAX_DECORATION)
            && look.color.is_none_or(|color| super::paint::solid(&color))
    }

    /// What is drawn for text of this size, whose font rises `ascent` over the baseline.
    pub(crate) fn scene(&self, font_size: f32, ascent: f32) -> Option<SceneDecoration> {
        let look = self.look();
        let style = look.style.filter(|style| *style != DecorationStyle::Solid);
        let thickness = look.thickness.unwrap_or((font_size / 10.0).max(1.0));
        let offset = match look.line.as_str() {
            "underline" => (look.offset).unwrap_or((thickness / 2.0).ceil().max(1.0)),
            "line-through" => -ascent / 3.0 - thickness / 2.0,
            _ => return None,
        };
        let thickness = match (look.thickness, style) {
            (Some(authored), _) => authored,
            // By itself a line is whole pixels thick, but for a wave. Dots and dashes are as long as
            // Chromium has them then.
            (None, None | Some(DecorationStyle::Double)) => thickness.trunc(),
            (None, Some(DecorationStyle::Wavy)) => thickness,
            (None, _) => thickness.round(),
        };
        (thickness > 0.0).then_some(SceneDecoration {
            line: look.line,
            offset,
            thickness,
            style,
            color: look.color,
        })
    }

    /// Where an underline makes room for ink, when it does.
    pub(crate) fn ink_band(&self, font_size: f32) -> Option<InkBand> {
        let Self::Look(look) = self else {
            return None;
        };
        if look.skip_ink != Some(true) || look.line != "underline" {
            return None;
        }
        let drawn = self.scene(font_size, 0.0)?;
        let (top, bottom) = drawn.covers();
        // Ink that reaches in by less than half a pixel does not count.
        let (top, bottom) = (drawn.offset + top + 0.5, drawn.offset + bottom - 0.5);
        let middle = (top + bottom) / 2.0;
        Some(InkBand {
            top: top.min(middle),
            bottom: bottom.max(middle),
            reach: drawn.thickness.min(13.0),
        })
    }
}

/// A request for the ink of each line between two heights, px down from the baseline, with
/// `reach` px more on both sides ([`super::TextLine::gaps`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct InkBand {
    pub top: f32,
    pub bottom: f32,
    pub reach: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SceneDecoration {
    pub line: String,
    /// From the baseline to the top of the line, px down; drawn at a whole px.
    pub offset: f32,
    pub thickness: f32,
    /// Omitted when solid (this and `color`: Vello, SVG and the HTML preview only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<DecorationStyle>,
    /// Omitted when it is that of the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// A wave: cubics from one point of its middle line to the next, two `step`s apart, with both
/// control points halfway, one `rise` below the middle and one as far above.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wave {
    pub step: f32,
    pub rise: f32,
    /// From the top of the line, as a solid one has it.
    pub middle: f32,
}

impl SceneDecoration {
    /// From the top of a double line to the top of its second one.
    pub fn second(&self) -> f32 {
        (self.thickness + 1.0).round()
    }

    pub fn wave(&self) -> Wave {
        let below = match self.line.as_str() {
            "underline" => self.second(),
            _ => 0.0,
        };
        Wave {
            step: (2.0 * self.thickness).floor() + 1.5,
            rise: (3.0 * self.thickness).floor() + 1.5,
            middle: below + 0.5,
        }
    }

    /// The first and the last px it covers, from the top of the line.
    pub fn covers(&self) -> (f32, f32) {
        match self.style {
            Some(DecorationStyle::Double) => (0.0, self.second() + self.thickness),
            Some(DecorationStyle::Wavy) => {
                let wave = self.wave();
                // Where such a cubic is highest: 1/(2√3) of its control points.
                let reach = wave.rise * 0.288_675_13 + self.thickness / 2.0;
                (wave.middle - reach, wave.middle + reach)
            }
            _ => (0.0, self.thickness),
        }
    }
}
