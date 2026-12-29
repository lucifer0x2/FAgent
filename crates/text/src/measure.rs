use crate::{
    ellipsize, transform_text, wrap_text, Font, MeasureRequest, Measurement, TextError, TextLine,
    MAX_TEXT_BYTES,
};
use std::collections::HashMap;

fn ceil64(value: f64) -> f32 {
    (value.max(0.0) * 64.0).ceil() as f32 / 64.0
}
fn round64(value: f64) -> f32 {
    (value * 64.0 + 0.5).floor() as f32 / 64.0
}

/// U+2026 when the font maps it, else three full stops. Never text-transformed.
fn marker(font: &Font) -> Result<&'static str, TextError> {
    Ok(if font.missing_codepoints("\u{2026}")?.is_empty() {
        "\u{2026}"
    } else {
        "..."
    })
}

pub fn measure(font: &Font, r: &MeasureRequest) -> Result<Measurement, TextError> {
    if r.text.len() > MAX_TEXT_BYTES {
        return Err(TextError::TextLimit);
    }
    if !r.line_height.is_finite()
        || !(0.0..=10000.0).contains(&r.line_height)
        || r.width.is_some_and(|w| !w.is_finite())
        || r.max_lines == Some(0)
        || r.text_overflow
            .as_deref()
            .is_some_and(|o| o != "clip" && o != "ellipsis")
    {
        return Err(TextError::InvalidRequest);
    }
    let typed;
    let is_typed = !r.font_features.is_empty() || !r.font_variations.is_empty();
    let font = match is_typed {
        true => {
            typed = font.typed(&r.font_features, &r.font_variations);
            &typed
        }
        false => font,
    };
    let extents = font.line_extents(r.font_size)?;
    let metrics = extents.metrics();
    let spacing = r.letter_spacing.unwrap_or(0.0);
    // Validate tracking even for empty text.
    font.positioned_run("", r.font_size, spacing)?;
    let rendered = transform_text(&r.text, r.text_transform.as_deref())?;
    let max_width = r.width.map_or(f32::INFINITY, |w| w.max(0.0));
    let mut widths = HashMap::<String, f32>::new();
    let mut error = None;
    let mut fits = |text: &str| {
        if error.is_some() {
            return true;
        }
        let width = if let Some(width) = widths.get(text) {
            *width
        } else {
            match font.positioned_run(text, r.font_size, spacing) {
                Ok(run) => {
                    let width = ceil64(run.advance);
                    // Bound retained candidate strings; emergency splitting otherwise caches
                    // every growing prefix and takes quadratic memory for a long word.
                    if widths.len() < 256 && text.len() <= 4096 {
                        widths.insert(text.to_owned(), width);
                    }
                    width
                }
                Err(err) => {
                    error = Some(err);
                    return true;
                }
            }
        };
        width <= max_width
    };
    let mut texts = wrap_text(&rendered, &mut fits);
    // The last kept line before its marker also sizes a hug box, so measuring again at the
    // reported width keeps the same lines.
    let mut cut_line = None;
    let mut inserted_marker = None;
    if let Some(kept) = r.max_lines.map(|n| n as usize) {
        if texts.len() > kept {
            texts.truncate(kept);
            if r.text_overflow.as_deref() == Some("ellipsis") {
                let last = texts.pop().unwrap_or_default();
                let mark = marker(font)?;
                texts.push(ellipsize(&last, mark, &mut fits));
                inserted_marker = Some(mark);
                cut_line = Some(last);
            }
        }
    }
    if let Some(err) = error {
        return Err(err);
    }
    // Layout is that of a 1x screen. A picture of another scale moves the lines when it is drawn.
    let baseline = extents.baseline(r.line_height, 1.0);
    let mut measurement = Measurement {
        height: round64(texts.len() as f64 * r.line_height as f64),
        ascent: metrics.ascent,
        missing: font.missing_codepoints(&rendered)?,
        typed: match r.ink_band {
            Some(_) => cfg!(feature = "gaps"),
            None => is_typed,
        },
        missing_features: font.lacks_features(&r.font_features),
        missing_axes: font.lacks_axes(&r.font_variations),
        ..Measurement::default()
    };
    if let Some(mark) = inserted_marker {
        // A font with neither U+2026 nor a full stop paints the marker as missing glyphs.
        measurement.missing.extend(font.missing_codepoints(mark)?);
        measurement.missing.sort_unstable();
        measurement.missing.dedup();
    }
    if let Some(line) = cut_line {
        let run = font.positioned_run(&line, r.font_size, spacing)?;
        measurement.width = ceil64(run.advance);
    }
    for (index, text) in texts.into_iter().enumerate() {
        let run = font.positioned_run(&text, r.font_size, spacing)?;
        let width = ceil64(run.advance);
        let ink_bounds = Some(font.ink_bounds(&run, r.font_size)?);
        let gaps = match &r.ink_band {
            #[cfg(feature = "gaps")]
            Some(band) => font.gaps(&run, r.font_size, band, width)?.into(),
            _ => Box::default(),
        };
        measurement.width = measurement.width.max(width);
        measurement.lines.push(TextLine {
            text,
            x: 0.0,
            y: round64(index as f64 * r.line_height as f64 + baseline),
            width,
            ink_bounds,
            gaps,
        });
    }
    Ok(measurement)
}
