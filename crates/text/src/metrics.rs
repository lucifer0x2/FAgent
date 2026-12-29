use crate::{Bounds, Font, PositionedRun, TextError};

/// Height of a line of a font above and below the baseline at one size, CSS px, not rounded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineExtents {
    ascent: f64,
    descent: f64,
}

impl LineExtents {
    /// How far, in device px, a length may be short of a whole number or a half and still count as
    /// it. A product with a scale such as 2.2 misses it by its last bits, and in an export of a
    /// given width by more: its scale is up to 1e-6 / width under the exact one, so that the picture
    /// does not get a column too many. Not for scale 1, whose baselines are those of the layout.
    pub const SLACK: f64 = 1e-5;

    /// Rounded to whole px of a screen with `scale` device px per CSS px.
    fn rounded(&self, scale: f64) -> (f64, f64) {
        let slack = if scale == 1.0 { 0.0 } else { Self::SLACK };
        (
            (self.ascent * scale + slack).round(),
            (self.descent * scale + slack).round(),
        )
    }

    pub fn metrics(&self) -> FontMetrics {
        let (ascent, descent) = self.rounded(1.0);
        FontMetrics {
            ascent: ascent as f32,
            descent: descent as f32,
        }
    }

    /// Whole device px from the top of a line box to its baseline, on a screen with `scale`
    /// device px per CSS px.
    ///
    /// Chrome lays a page out in device px: it rounds ascent and descent to them, and rounds down
    /// half of what they leave of `line_height`. So the same text may sit a little higher or lower
    /// on another screen: at 2x every second text does, nearly always by half a CSS px. Read from
    /// the pixels of Chrome 156 on macOS at 1x, 1.5x, 2x and 3x, for 20 sizes from 10 to 64 px with
    /// 8 line heights each, in Noto Sans, Lato and Georgia.
    ///
    /// That is a screen of that scale, also one from `--force-device-scale-factor`. A page whose
    /// scale is only emulated (the device mode of the developer tools, `deviceScaleFactor` of
    /// Playwright) is laid out for 1x and then enlarged.
    pub fn baseline(&self, line_height: f32, scale: f64) -> f64 {
        let (ascent, descent) = self.rounded(scale);
        let leading = f64::from(line_height) * scale - ascent - descent;
        // A line height times 4/3 may miss a whole number by its last bits. Between two line
        // heights there is far more than this.
        let slack = if scale == 1.0 { 1e-9 } else { Self::SLACK };
        ascent + (leading / 2.0 + slack).floor()
    }
}

/// Canvas font bounding ascent/descent in logical pixels, independent of line contents.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontMetrics {
    pub ascent: f32,
    pub descent: f32,
}

impl Font {
    /// CoreText's hhea line extents, as macOS Chrome takes them.
    /// Never substitutes the global head glyph bbox or a text-specific ink box.
    pub fn line_extents(&self, size: f32) -> Result<LineExtents, TextError> {
        if !size.is_finite() || !(1.0..=10000.0).contains(&size) {
            return Err(TextError::InvalidRequest);
        }
        let instance = self.shaping_font_at_size(size)?;
        let metrics = instance.metrics();
        let line = metrics.hhea_line.ok_or(TextError::FontDecode)?;
        let scale = size as f64 / self.inner.units_per_em() as f64;
        Ok(LineExtents {
            ascent: line.ascender.to_f64() * scale,
            descent: -line.descender.to_f64() * scale,
        })
    }

    /// macOS Chrome's integer font metrics at 1x.
    pub fn metrics(&self, size: f32) -> Result<FontMetrics, TextError> {
        Ok(self.line_extents(size)?.metrics())
    }

    /// Unhinted extents of the shared paint run, with Canvas's conservative negative
    /// advance overflow bound. This never moves glyphs; empty lines have a zero box.
    pub fn ink_bounds(&self, run: &PositionedRun, size: f32) -> Result<Bounds, TextError> {
        if !size.is_finite() || !(1.0..=10000.0).contains(&size) {
            return Err(TextError::InvalidRequest);
        }
        let scale = size as f64 / self.inner.units_per_em() as f64;
        let instance = self.shaping_font_at_size(size)?;
        let metrics = instance
            .glyph_metrics()
            .with_extents_source_order(skrifa::GlyphSourceOrder::OUTLINES);
        let mut bounds: Option<(f64, f64, f64, f64)> = None;
        for glyph in &run.glyphs {
            let Some(ink) = metrics.extents(glyph.id) else {
                continue;
            };
            if ink.width == 0.0 || ink.height == 0.0 {
                continue;
            }
            let x = glyph.x + ink.x_bearing as f64 * scale;
            let y = glyph.y - ink.y_bearing as f64 * scale;
            let right = x + ink.width as f64 * scale;
            let bottom = y + ink.height as f64 * scale;
            bounds = Some(match bounds {
                Some((l, t, r, b)) => (l.min(x), t.min(y), r.max(right), b.max(bottom)),
                None => (x, y, right, bottom),
            });
        }
        let (mut x, y, right, bottom) = bounds.unwrap_or_default();
        if bounds.is_some() && run.advance < 0.0 {
            // Blink PlainTextNode::Shape expands a negative-width run's left edge
            // to its signed advance, leaving the right edge and glyphs unchanged.
            // This is a conservative Canvas metric, not additional painted ink.
            x = x.min(run.advance);
        }
        Ok(Bounds {
            x: x as f32,
            y: y as f32,
            width: (right - x) as f32,
            height: (bottom - y) as f32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 31/32 of the size, as fonts have it: at 20 px and 2.4x the ascent is 46.5 device px.
    #[test]
    fn an_ascent_on_a_half_is_rounded_alike_a_little_under_the_scale() {
        let line = LineExtents {
            ascent: 19.375,
            descent: 4.8,
        };
        for scale in [2.4, (240.0 - 1e-6) / 100.0] {
            assert_eq!(line.baseline(28.0, scale), 51.0, "{scale}");
        }
    }
}
