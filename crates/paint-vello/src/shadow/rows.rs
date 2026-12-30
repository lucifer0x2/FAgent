//! Shadows of outlines that are too soft for the filter: far zoomed in, or softer than the screen is
//! large. They have nothing finer than their blur, so few values say what they look like: those are
//! computed from how much of each cell of a grid the outlines cover, and painted as rows of pixels,
//! each a gradient from value to value.
use crate::color;
use crate::painter::Painter;
use fagent_vector::{join::combine, Op};
use vello_common::kurbo::{flatten, Affine, PathEl, Point, Rect};
use vello_common::peniko::{Color, Compose, Gradient};

/// Cells of the grid for one standard deviation. Between two of them the blur is straight to within
/// 1/500 of the shadow.
const CELLS: f64 = 4.0;
/// Rows for one standard deviation: from one to the next the shadow changes by 1/80 at most.
const ROWS: f64 = 32.0;
/// Beyond this many standard deviations nothing is left of it.
const REACH: f64 = 3.0;

/// Paints the shadow in `color` of `shapes`, blurred by `sigma`, as far as it is in `view`. Returns the
/// number of layers pushed.
pub(super) fn paint<P: Painter>(
    p: &mut P,
    shapes: &[Filled],
    sigma: f64,
    color: Color,
    camera: Affine,
    view: Option<Rect>,
) -> usize {
    let around = |all: Rect| all.inflate(REACH * sigma, REACH * sigma);
    let Some(all) = shapes.iter().map(|s| s.area).reduce(|a, b| a.union(b)) else {
        return 0;
    };
    let shown = view.map_or(around(all), |view| around(all).intersect(view));
    if shown.width() <= 0.0 || shown.height() <= 0.0 {
        return 0;
    }
    let grid = Grid::new(shown, sigma);
    let values = grid.blurred(shapes, sigma);

    let scale = camera.determinant().abs().sqrt();
    let height = (sigma * scale / ROWS).floor();
    p.set_transform(camera);
    let fill = |p: &mut P, strip: Rect| {
        let row = grid.row(&values, strip.center().y);
        if row.iter().all(|v| *v < 1e-3) {
            return;
        }
        let last = (row.len() - 1) as f32;
        let stops = row.iter().enumerate().map(|(i, value)| {
            let color = color.multiply_alpha(value.clamp(0.0, 1.0) as f32);
            (i as f32 / last, color)
        });
        let stops: Vec<_> = stops.collect();
        let (x0, x1) = (grid.x(0), grid.x(row.len() - 1));
        let line = Gradient::new_linear((x0, 0.0), (x1, 0.0)).with_stops(&stops[..]);
        p.set_paint(line.into());
        p.fill_rect(&strip);
    };
    let rows = |top: f64, bottom: f64, height: f64| {
        let (first, end) = (
            (top / height).floor() as i64,
            (bottom / height).ceil() as i64,
        );
        (first..end).map(move |row| (row, row as f64 * height))
    };
    let [_, b, c, ..] = camera.as_coeffs();
    let mut layers = 0;
    if b == 0.0 && c == 0.0 {
        // Of whole device pixels: their edges must not show.
        let device = camera.transform_rect_bbox(shown);
        let (back, height) = (camera.inverse(), height.max(1.0));
        let (left, right) = (device.x0.floor(), device.x1.ceil());
        for (_, y) in rows(device.y0, device.y1, height) {
            fill(
                p,
                back.transform_rect_bbox(Rect::new(left, y, right, y + height)),
            );
        }
    } else {
        // Turned, their edges run through pixels, of which the rows on both sides have a part. Every other
        // row is in the other layer, so that these add up; two rows further on it is another pixel.
        let height = height.max(2.0) / scale;
        layers = 3;
        p.push_opacity_layer(1.0);
        for half in 0..2 {
            p.push_blend_layer(Compose::Plus.into(), 1.0);
            let half =
                rows(shown.y0, shown.y1, height).filter(|(row, _)| row.rem_euclid(2) == half);
            for (_, y) in half {
                fill(p, Rect::new(shown.x0, y, shown.x1, y + height));
            }
            p.pop_layer();
        }
        p.pop_layer();
    }
    p.set_paint(color::solid_color(Some(color), 1.0).unwrap_or(color).into());
    layers
}

/// Something that is filled, as lines, and the box around it.
#[derive(Debug)]
pub(crate) struct Filled {
    lines: Vec<(Point, Point)>,
    area: Rect,
    even_odd: bool,
    /// With what those before it cover.
    op: Op,
}

impl Filled {
    /// Of `path`, in scene px; `None` when it covers nothing.
    pub fn new(path: impl Iterator<Item = PathEl>, even_odd: bool) -> Option<Self> {
        let mut lines = Vec::new();
        let (mut start, mut last) = (Point::ZERO, Point::ZERO);
        // Far finer than the blur.
        flatten(path, 0.05, |el| {
            let to = match el {
                PathEl::MoveTo(p) => {
                    // A fill closes what is open.
                    lines.push((last, start));
                    (start, last) = (p, p);
                    return;
                }
                PathEl::ClosePath => start,
                PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => p,
            };
            lines.push((last, to));
            last = to;
        });
        lines.push((last, start));
        lines.retain(|(from, to)| from != to);
        let around = lines.iter().map(|(from, to)| Rect::from_points(*from, *to));
        let area = around.reduce(|a, b| a.union(b));
        Some(Self {
            lines,
            area: area?,
            even_odd,
            op: Op::Union,
        })
    }

    pub fn joined(self, op: Op) -> Self {
        Self { op, ..self }
    }
}

/// Values at the crossings of lines `step` apart, which are the same whatever is in view.
struct Grid {
    step: f64,
    /// The first line and the number of them, in both directions.
    x: (i64, usize),
    y: (i64, usize),
}

impl Grid {
    fn new(shown: Rect, sigma: f64) -> Self {
        let step = sigma / CELLS;
        let lines = |low: f64, high: f64| {
            let first = (low / step).floor() as i64;
            (first, ((high / step).ceil() as i64 - first) as usize + 1)
        };
        Self {
            step,
            x: lines(shown.x0, shown.x1),
            y: lines(shown.y0, shown.y1),
        }
    }

    fn x(&self, index: usize) -> f64 {
        (self.x.0 + index as i64) as f64 * self.step
    }

    /// How much of the cell around each crossing `shapes` cover, blurred: row by row.
    fn blurred(&self, shapes: &[Filled], sigma: f64) -> Vec<f64> {
        let reach = ((REACH + 0.5) * CELLS).ceil() as usize;
        let weight = |i: usize| {
            let away = (i as f64 - reach as f64) / CELLS;
            (-away * away / 2.0).exp()
        };
        let weights: Vec<f64> = (0..=2 * reach).map(weight).collect();
        let sum: f64 = weights.iter().sum();
        // Cells from so far outside count.
        let (columns, rows) = (self.x.1 + 2 * reach, self.y.1 + 2 * reach);
        let first = (self.x.0 - reach as i64, self.y.0 - reach as i64);
        let covered = coverage(shapes, self.step, first, (columns, rows), sigma);
        let along = |cells: &[f64], at: usize, stride: usize| -> f64 {
            let cells = cells[at..].iter().step_by(stride);
            cells.zip(&weights).map(|(cell, w)| cell * w).sum::<f64>() / sum
        };
        let mut wide = Vec::with_capacity(self.x.1 * rows);
        for row in 0..rows {
            let cells = &covered[row * columns..][..columns];
            wide.extend((0..self.x.1).map(|x| along(cells, x, 1)));
        }
        let at = (0..self.y.1).flat_map(|y| (0..self.x.1).map(move |x| (x, y)));
        at.map(|(x, y)| along(&wide, y * self.x.1 + x, self.x.1))
            .collect()
    }

    /// The values along a level line at `y`.
    fn row(&self, values: &[f64], y: f64) -> Vec<f64> {
        let at = (y / self.step - self.y.0 as f64).clamp(0.0, self.y.1 as f64 - 1.0);
        let above = (at as usize).min(self.y.1.saturating_sub(2));
        let part = at - above as f64;
        let line = |i: usize| &values[i * self.x.1..][..self.x.1];
        let below = line((above + 1).min(self.y.1 - 1));
        let both = line(above).iter().zip(below);
        both.map(|(a, b)| a + (b - a) * part).collect()
    }
}

/// `spans` in order, those that overlap as one.
fn as_one(mut spans: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    spans.dedup_by(|next, kept| {
        let meet = next.0 <= kept.1;
        kept.1 = if meet { kept.1.max(next.1) } else { kept.1 };
        meet
    });
    spans
}

/// The covered part of each cell: `size` columns and rows of `step`, the first with its middle at
/// `first` steps.
fn coverage(
    shapes: &[Filled],
    step: f64,
    first: (i64, i64),
    (columns, rows): (usize, usize),
    sigma: f64,
) -> Vec<f64> {
    let (x0, y0) = ((first.0 as f64 - 0.5) * step, (first.1 as f64 - 0.5) * step);
    // Lines close enough for the thin parts of letters and icons.
    let height = shapes.iter().map(|s| s.area.height()).fold(sigma, f64::min);
    let per_cell = (step / (height / 24.0)).ceil().clamp(4.0, 64.0);
    let apart = step / per_cell;
    let count = rows * per_cell as usize;
    let mut spans: Vec<Vec<(f64, f64)>> = vec![Vec::new(); count];
    let line = |y: f64| ((y - y0) / apart - 0.5).ceil().clamp(0.0, count as f64) as usize;
    let mut crossings: Vec<(usize, f64, i32)> = Vec::new();
    for shape in shapes {
        let before = match shape.op {
            Op::Union => None,
            _ => Some(std::mem::replace(&mut spans, vec![Vec::new(); count])),
        };
        crossings.clear();
        for &(a, b) in &shape.lines {
            let (upper, lower, turn) = if a.y < b.y { (a, b, 1) } else { (b, a, -1) };
            for i in line(upper.y)..line(lower.y) {
                let y = y0 + (i as f64 + 0.5) * apart;
                let x = upper.x + (y - upper.y) / (lower.y - upper.y) * (lower.x - upper.x);
                crossings.push((i, x, turn));
            }
        }
        crossings.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut winding = 0;
        for pair in crossings.windows(2) {
            winding += pair[0].2;
            let is_in = match shape.even_odd {
                true => winding % 2 != 0,
                false => winding != 0,
            };
            if is_in && pair[0].0 == pair[1].0 {
                spans[pair[0].0].push((pair[0].1, pair[1].1));
            }
        }
        let rows = spans.iter_mut().zip(before.into_iter().flatten());
        rows.for_each(|(own, before)| *own = combine(&as_one(before), own, shape.op));
    }
    let mut cells = vec![0.0; columns * rows];
    for (i, spans) in spans.iter_mut().enumerate() {
        let cells = &mut cells[i / per_cell as usize * columns..][..columns];
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut done = f64::MIN;
        for &(from, to) in &*spans {
            // Where shapes overlap is covered once.
            let (from, to) = (from.max(done), to.max(done));
            done = to;
            let (a, b) = ((from - x0) / step, (to - x0) / step);
            let last = b.min(columns as f64).ceil().max(0.0) as usize;
            for (cell, covered) in cells
                .iter_mut()
                .enumerate()
                .take(last)
                .skip(a.max(0.0) as usize)
            {
                let cell = cell as f64;
                *covered += (b.min(cell + 1.0) - a.max(cell)).max(0.0) / per_cell;
            }
        }
    }
    cells
}
