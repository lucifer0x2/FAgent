//! Where the ink of a line reaches into a band along it: an underline that skips ink leaves that
//! out (CSS `text-decoration-skip-ink`). As in Chromium each glyph counts from the first to the
//! last of its ink in the band.
use crate::{Font, PositionedRun, TextError};
use fagent_layout::InkBand;
use skrifa::{DrawMemory, PathSink, ScalerFont};

/// Pieces a curve is cut into.
const PIECES: u8 = 16;

impl Font {
    /// From and to, px from the line's origin, in order and apart from each other, between 0 and
    /// `width`.
    pub fn gaps(
        &self,
        run: &PositionedRun,
        size: f32,
        band: &InkBand,
        width: f32,
    ) -> Result<Vec<[f32; 2]>, TextError> {
        let scale = size / f32::from(self.inner.units_per_em());
        let instance = self.shaping_font_at_size(size)?;
        let metrics = instance
            .glyph_metrics()
            .with_extents_source_order(skrifa::GlyphSourceOrder::OUTLINES);
        let scaler = ScalerFont::unhinted(instance.clone(), None);
        let mut gaps: Vec<[f32; 2]> = Vec::new();
        for glyph in &run.glyphs {
            let (x, y) = (glyph.x as f32, glyph.y as f32);
            // Font units are y-up.
            let units = |px: f32| (y - px) / scale;
            let (low, high) = (units(band.bottom), units(band.top));
            let reaches = metrics.extents(glyph.id).is_some_and(|ink| {
                let top = ink.y_bearing;
                top >= low && top - ink.height <= high
            });
            if !reaches {
                continue;
            }
            let mut found = Found::new(low, high);
            let outline = scaler.outline(glyph.id);
            if let Some(outline) = outline {
                (outline.draw(DrawMemory::Scratch, &mut found)).map_err(|_| TextError::Shape)?;
            }
            if found.from <= found.to {
                // On the grid of measured widths.
                let from = (64.0 * (x + found.from * scale - band.reach)).floor() / 64.0;
                let to = (64.0 * (x + found.to * scale + band.reach)).ceil() / 64.0;
                gaps.push([from.max(0.0), to.min(width)]);
            }
        }
        gaps.retain(|[from, to]| from < to);
        gaps.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut apart: Vec<[f32; 2]> = Vec::with_capacity(gaps.len());
        for [from, to] in gaps {
            match apart.last_mut() {
                Some(last) if from <= last[1] => last[1] = last[1].max(to),
                _ => apart.push([from, to]),
            }
        }
        Ok(apart)
    }
}

/// The first and the last x of an outline between two heights, in font units.
struct Found {
    low: f32,
    high: f32,
    from: f32,
    to: f32,
    start: (f32, f32),
    at: (f32, f32),
}

impl Found {
    fn new(low: f32, high: f32) -> Self {
        Self {
            low,
            high,
            from: f32::INFINITY,
            to: f32::NEG_INFINITY,
            start: (0.0, 0.0),
            at: (0.0, 0.0),
        }
    }

    fn curve(&mut self, at: impl Fn(f32) -> (f32, f32)) {
        for piece in 1..=PIECES {
            let (x, y) = at(f32::from(piece) / f32::from(PIECES));
            self.line_to(x, y);
        }
    }
}

impl PathSink for Found {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = (x, y);
        self.at = (x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let ((x0, y0), (x1, y1)) = (self.at, (x, y));
        self.at = (x, y);
        if y0.max(y1) < self.low || y0.min(y1) > self.high {
            return;
        }
        // Its two ends in the band.
        for y in [y0, y1].map(|y| y.clamp(self.low, self.high)) {
            let x = match y0 == y1 {
                true => [x0, x1],
                false => [x0 + (x1 - x0) * (y - y0) / (y1 - y0); 2],
            };
            self.from = self.from.min(x[0]).min(x[1]);
            self.to = self.to.max(x[0]).max(x[1]);
        }
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (x0, y0) = self.at;
        self.curve(|t| {
            let (a, b, c) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
            (a * x0 + b * cx + c * x, a * y0 + b * cy + c * y)
        });
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (x0, y0) = self.at;
        self.curve(|t| {
            let u = 1.0 - t;
            let [a, b, c, d] = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            (
                a * x0 + b * ax + c * bx + d * x,
                a * y0 + b * ay + c * by + d * y,
            )
        });
    }

    fn close(&mut self) {
        let (x, y) = self.start;
        self.line_to(x, y);
    }
}
