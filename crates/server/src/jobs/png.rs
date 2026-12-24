use crate::error::{ApiError, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

/// Pixels one PNG may hold: the render budget shared with `fagent_layout::MAX_PIXELS`,
/// `fagent_scene_input::check_viewport` and the paint backends.
pub const MAX_PIXELS: f64 = 16_000_000.0;
/// Pixels one exported PNG may hold on the native backend, which draws targets above
/// [`MAX_PIXELS`] in row bands (Task 57): any frame that lays out exports at 2x.
pub const EXPORT_MAX_PIXELS: f64 = 64_000_000.0;
/// Largest side of a target drawn in one pass (`vello_cpu` targets are u16-sized), and the
/// largest width of a banded one.
pub const MAX_SIDE: f64 = 65_535.0;
/// Largest render and export scale.
const MAX_SCALE: f64 = 4.0;

/// Device-pixel limits of one PNG: its area and each side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    pub pixels: f64,
    pub width: f64,
    pub height: f64,
}
/// `render_frame`, viewports and every Chromium PNG: one pass of at most 16,000,000 px.
pub const FRAME: Budget = Budget {
    pixels: MAX_PIXELS,
    width: MAX_SIDE,
    height: MAX_SIDE,
};
/// A native export PNG: banded above 16,000,000 px, so only its width is u16-limited.
pub const EXPORT: Budget = Budget {
    pixels: EXPORT_MAX_PIXELS,
    width: MAX_SIDE,
    height: f64::INFINITY,
};

impl Budget {
    /// Whether the surface, rounded up to whole device pixels per side, fits.
    pub fn fits(self, width: f64, height: f64, scale: f64) -> bool {
        pixels(width, height, scale) <= self.pixels
            && (width * scale).ceil() <= self.width
            && (height * scale).ceil() <= self.height
    }
}

/// Device pixels of a `width`×`height` CSS-pixel surface at `scale`, rounded up per side as
/// the paint backends allocate it.
pub fn pixels(width: f64, height: f64, scale: f64) -> f64 {
    (width * scale).ceil() * (height * scale).ceil()
}

/// The largest scale, in hundredths and at most 4, at which `width`×`height` fits `budget`
/// (area and sides); 0 when not even 0.01 fits.
pub fn max_scale(width: f64, height: f64, budget: Budget) -> f64 {
    let fit = (budget.pixels / (width * height))
        .sqrt()
        .min(budget.width / width)
        .min(budget.height / height);
    let mut hundredths = (fit * 100.0).floor().min(MAX_SCALE * 100.0);
    while hundredths > 0.0 && !budget.fits(width, height, hundredths / 100.0) {
        hundredths -= 1.0;
    }
    hundredths.max(0.0) / 100.0
}

/// `PIXEL_BUDGET` for a `width`×`height` surface at `scale` outside `budget`, with the numbers
/// an agent needs to retry: `maxPixels`, `requestedPixels` and `maxScale` (largest scale that
/// fits, two decimals), plus `maxSide` when a side, not the area, is too long.
pub fn pixel_budget(width: f64, height: f64, scale: f64, budget: Budget) -> ApiError {
    let requested = pixels(width, height, scale);
    let max = max_scale(width, height, budget);
    let (w, h) = ((width * scale).ceil(), (height * scale).ceil());
    let error = if requested <= budget.pixels && (w > budget.width || h > budget.height) {
        let side = if w > budget.width {
            budget.width
        } else {
            budget.height
        };
        let message = format!(
            "{width}×{height} at scale {scale} is {}×{} pixels, a side above the {} pixel limit; use scale {max} or less, or a smaller viewport or node",
            group(w),
            group(h),
            group(side)
        );
        ApiError::new("PIXEL_BUDGET", &message).with_detail("maxSide", json!(side as u64))
    } else {
        let message = format!(
            "{width}×{height} at scale {scale} needs {} pixels, above the {} pixel budget; use scale {max} or less, or a smaller viewport or node",
            group(requested),
            group(budget.pixels)
        );
        ApiError::new("PIXEL_BUDGET", &message)
    };
    error
        .with_detail("maxPixels", json!(budget.pixels as u64))
        .with_detail("requestedPixels", json!(requested as u64))
        .with_detail("maxScale", json!(max))
}

/// `Err(PIXEL_BUDGET)` when the surface, rounded up to whole device pixels as the paint
/// backends allocate it, is outside `budget` (the same rule as the request check).
pub fn check_pixels(width: f64, height: f64, scale: f64, budget: Budget) -> Result<()> {
    if !budget.fits(width, height, scale) {
        return Err(pixel_budget(width, height, scale, budget));
    }
    Ok(())
}

/// A paint backend's `PIXEL_BUDGET` for a surface outside `budget` once rounded up to whole
/// pixels gains the numbers; any other error, or a budget failure for another reason (such as
/// one layer), passes through unchanged.
pub fn explain(
    error: ApiError,
    surface: Option<(f64, f64)>,
    scale: f64,
    budget: Budget,
) -> ApiError {
    match surface {
        Some((width, height))
            if error.0.code == "PIXEL_BUDGET" && !budget.fits(width, height, scale) =>
        {
            pixel_budget(width, height, scale, budget)
        }
        _ => error,
    }
}

/// CSS-pixel size of the surface a scene paints, from its provenance viewport.
pub fn surface(scene: &Value) -> Option<(f64, f64)> {
    let viewport = &scene["provenance"]["viewport"];
    Some((viewport["width"].as_f64()?, viewport["height"].as_f64()?))
}

/// The layout's hug-root budget failure (`LAYOUT_INVALID`, the root grew past the budget at
/// scale 1), restated as `PIXEL_BUDGET` with the limit and the tallest height that fits the
/// viewport width. The grown height itself is not reported by the layout.
pub fn hug_budget(error: ApiError, viewport_width: Option<f64>) -> ApiError {
    if error.0.code != "LAYOUT_INVALID"
        || error.0.message != "Hug root height exceeds the viewport budget"
    {
        return error;
    }
    let Some(width) = viewport_width.filter(|w| *w > 0.0) else {
        return error;
    };
    // The paint budget counts the width rounded up to whole pixels.
    let max_height = (MAX_PIXELS / width.ceil()).floor();
    let message = format!(
        "The hug root grew taller than {} px, the most the {} pixel budget allows at width {width}; give the root a fixed height or render a narrower viewport",
        group(max_height),
        group(MAX_PIXELS)
    );
    ApiError::new("PIXEL_BUDGET", &message)
        .with_detail("maxPixels", json!(MAX_PIXELS as u64))
        .with_detail("maxHeight", json!(max_height as u64))
}

/// `16000000` as `16,000,000`.
fn group(n: f64) -> String {
    let digits = format!("{}", n.max(0.0).round() as u64);
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
/// Validated bytes travel with metadata; record publication never decodes again.
pub(super) struct Painted {
    pub value: Value,
    pub bytes: Vec<u8>,
}
pub(super) fn decode(value: &Value) -> Result<Vec<u8>> {
    let invalid = || {
        ApiError::new(
            "WORKER_FAILED",
            "Worker returned invalid PNG metadata or bytes",
        )
    };
    let bytes = STANDARD
        .decode(value["base64"].as_str().ok_or_else(invalid)?)
        .map_err(|_| invalid())?;
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return Err(invalid());
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    if width == 0
        || height == 0
        || u64::from(width) * u64::from(height) > 16_000_000
        || value["width"] != width
        || value["height"] != height
    {
        return Err(invalid());
    }
    Ok(bytes)
}
