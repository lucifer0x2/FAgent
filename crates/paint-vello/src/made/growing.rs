//! A blur that is not the same everywhere. Every pixel is mixed from the two of a few even blurs, each twice
//! as wide as the one before, that its own deviation is between, by how far it is from one to the other. On
//! what changes slowly that is off by nothing that shows, on hard edges and text by 5 % of the contrast at
//! the most. Mixing by the variance would be exact for the first and twice as far off for the others.
use super::make::{Canvas, Drawn};
use super::sampled::Sampled;
use crate::effects::Growing;
use fagent_layout::{Gradient, Run};
use vello_common::kurbo::{Point, Rect};

/// The finest blur has less than twice this deviation, in pixels of the picture. What is between nothing and
/// that is mixed from both.
const LEAST: f64 = 0.8;

/// How wide the blur is at each place of a box.
pub(super) struct Ramp {
    ends: [f64; 2],
    from: Point,
    /// Parts of the line for a px across and down.
    along: [f64; 2],
}

impl Ramp {
    pub fn new(growing: &Growing, area: Rect) -> Self {
        let line = Gradient::Linear {
            angle: growing.angle,
            from: None,
            to: None,
            stops: Vec::new(),
        };
        let (mut from, mut along) = (area.origin(), [0.0; 2]);
        if let Some(Run::Line { from: a, to: b }) = line.run([area.width(), area.height()]) {
            let across = [b[0] - a[0], b[1] - a[1]];
            let length = across[0].powi(2) + across[1].powi(2);
            if length > 0.0 {
                from += (a[0], a[1]);
                along = across.map(|v| v / length);
            }
        }
        Self {
            ends: growing.ends,
            from,
            along,
        }
    }

    /// How far along the line `(x, y)` is.
    fn part(&self, x: f64, y: f64) -> f64 {
        (x - self.from.x) * self.along[0] + (y - self.from.y) * self.along[1]
    }

    /// The standard deviation there.
    fn sigma(&self, part: f64) -> f64 {
        let [start, end] = self.ends;
        start + (end - start) * part.clamp(0.0, 1.0)
    }

    /// The standard deviations of the blurs that it is mixed from, finest first; 0 is none at all. `scale`
    /// is in pixels per px.
    fn blurs(&self, scale: f64) -> Vec<f64> {
        let [least, most] = [
            self.ends[0].min(self.ends[1]),
            self.ends[0].max(self.ends[1]),
        ];
        let mut all = vec![most];
        let finer = std::iter::successors(Some(most / 2.0), |sigma| Some(sigma / 2.0));
        all.extend(finer.take_while(|sigma| *sigma > least.max(LEAST / scale)));
        all.push(least);
        all.reverse();
        all
    }

    /// The box around the part of `area` where the blur is between `finest` and `widest`.
    fn within(&self, area: Rect, finest: f64, widest: f64) -> Option<Rect> {
        let [start, end] = self.ends;
        let part = |sigma: f64| (sigma - start) / (end - start);
        let (a, b) = (part(finest), part(widest));
        let (from, to) = (a.min(b), a.max(b));
        let (x0, y0, x1, y1) = (area.x0, area.y0, area.x1, area.y1);
        let mut shape = vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        for (limit, sign) in [(from, 1.0), (to, -1.0)] {
            let inside = |[x, y]: [f64; 2]| (self.part(x, y) - limit) * sign;
            let mut kept = Vec::new();
            for (i, &p) in shape.iter().enumerate() {
                let q = shape[(i + 1) % shape.len()];
                let (a, b) = (inside(p), inside(q));
                if a >= 0.0 {
                    kept.push(p);
                }
                if (a < 0.0) != (b < 0.0) {
                    let t = a / (a - b);
                    kept.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
                }
            }
            shape = kept;
        }
        let around = shape.iter().map(|&[x, y]| Rect::new(x, y, x, y));
        around.reduce(|a, b| a.union(b))
    }
}

/// The pixels of `canvas` with the blur of `ramp`. `blurred` gives an even one with a standard deviation in
/// a part of the scene, or what is not blurred at all for 0. What it gives none of lets through what is
/// behind the picture.
pub(super) fn mixed(
    canvas: &Canvas,
    ramp: &Ramp,
    blurred: &mut dyn FnMut(f64, Rect) -> Option<Drawn>,
) -> Vec<u8> {
    let (grid, (width, height)) = (canvas.grid(Point::ORIGIN), canvas.pixels_of());
    let sigmas = ramp.blurs(canvas.scale().0);
    let last = sigmas.len() - 1;
    // Each is seen between the ones beside it, and the first and the last one also beyond the line.
    let near = |i: usize| {
        let finer = i.checked_sub(1).map_or(f64::NEG_INFINITY, |i| sigmas[i]);
        (finer, sigmas.get(i + 1).copied().unwrap_or(f64::INFINITY))
    };
    let blurs: Vec<Option<Sampled>> = (0..=last)
        .map(|i| {
            let (finer, wider) = near(i);
            let shown = ramp.within(canvas.area, finer, wider)?;
            Some(Sampled::new(blurred(sigmas[i], shown)?))
        })
        .collect();
    let size = (width as usize, height as usize);
    let rows = blurs
        .iter()
        .map(|blur| blur.as_ref().map(|blur| blur.rows(grid, size.0)));
    let mut rows: Vec<_> = rows.collect();
    let mut out = Vec::with_capacity(size.0 * size.1 * 4);
    // The wider one of the two that the last pixel was mixed from.
    let mut i = last;
    for row in 0..size.1 {
        let [first, y] = grid.at(0, row);
        // Only what this row shows is worked out for it.
        let ends = [first, grid.at(size.0 - 1, row)[0]].map(|x| ramp.sigma(ramp.part(x, y)));
        let (least, most) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
        for (k, blur) in rows.iter_mut().enumerate() {
            let (finer, wider) = near(k);
            if let Some(blur) = blur {
                if finer <= most && least <= wider {
                    blur.go(y);
                }
            }
        }
        for column in 0..size.0 {
            let sigma = ramp.sigma(ramp.part(grid.at(column, row)[0], y));
            while i < last && sigma > sigmas[i] {
                i += 1;
            }
            while i > 1 && sigma < sigmas[i - 1] {
                i -= 1;
            }
            let share = (sigma - sigmas[i - 1]) / (sigmas[i] - sigmas[i - 1]);
            let share = share.clamp(0.0, 1.0) as f32;
            let color = |k: usize, share: f32| match &rows[k] {
                Some(blur) if share > 0.0 => blur.at(column).map(|v| v * share),
                _ => [0.0; 4],
            };
            let (finer, wider) = (color(i - 1, 1.0 - share), color(i, share));
            let mixed: [u8; 4] = std::array::from_fn(|k| (finer[k] + wider[k] + 0.5) as u8);
            out.extend_from_slice(&mixed);
        }
    }
    out
}
