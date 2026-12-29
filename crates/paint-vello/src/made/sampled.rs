//! Colors in between the pixels of a picture.
use super::make::Drawn;
use super::texture::Grid;
use vello_common::kurbo::Rect;

/// A premultiplied color, 0 to 255 each.
pub(super) type Color = [f32; 4];

/// A picture to look up colors in between the pixels of. Beyond its edges it goes on as there.
pub(super) struct Sampled {
    pixels: Vec<Color>,
    size: (u32, u32),
    area: Rect,
    /// Pixels per px.
    scale: [f64; 2],
}

/// Between which two pixels of a row or a column something is, and how far on the way.
type Place = (usize, usize, f32);

#[inline]
fn place(v: f64, side: u32) -> Place {
    let v = (v as f32).clamp(0.0, (side - 1) as f32);
    let first = v as u32;
    (
        first as usize,
        (first + 1).min(side - 1) as usize,
        v - first as f32,
    )
}

#[inline]
fn between(a: Color, b: Color, part: f32) -> Color {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * part)
}

impl Sampled {
    pub fn new((rgba, size, area): Drawn) -> Self {
        let pixels = rgba.as_chunks::<4>().0.iter();
        let scale = [
            f64::from(size.0) / area.width(),
            f64::from(size.1) / area.height(),
        ];
        Self {
            pixels: pixels.map(|pixel| pixel.map(f32::from)).collect(),
            size,
            area,
            scale,
        }
    }

    fn column(&self, x: f64) -> Place {
        place((x - self.area.x0) * self.scale[0] - 0.5, self.size.0)
    }

    fn row(&self, y: f64) -> Place {
        place((y - self.area.y0) * self.scale[1] - 0.5, self.size.1)
    }

    /// The color at a place of the scene.
    #[inline]
    pub fn at(&self, [x, y]: [f64; 2]) -> Color {
        let (left, right, over) = self.column(x);
        let (top, bottom, down) = self.row(y);
        let line = |row: usize| {
            let row = row * self.size.0 as usize;
            between(self.pixels[row + left], self.pixels[row + right], over)
        };
        between(line(top), line(bottom), down)
    }

    /// To look up the first `width` places in each row of `grid`, one row after the other.
    pub fn rows(&self, grid: Grid, width: usize) -> Rows<'_> {
        let columns = (0..width).map(|column| self.column(grid.at(column, 0)[0]));
        Rows {
            of: self,
            columns: columns.collect(),
            line: Vec::new(),
        }
    }
}

/// [`Sampled::at`] for a grid, with half of the work done once for a row.
pub(super) struct Rows<'a> {
    of: &'a Sampled,
    columns: Vec<Place>,
    line: Vec<Color>,
}

impl Rows<'_> {
    /// Goes to the row at `y`, px of the scene.
    pub fn go(&mut self, y: f64) {
        let (top, bottom, down) = self.of.row(y);
        let width = self.of.size.0 as usize;
        let line = |row: usize| &self.of.pixels[row * width..][..width];
        let pairs = line(top).iter().zip(line(bottom));
        self.line.clear();
        self.line.extend(pairs.map(|(a, b)| between(*a, *b, down)));
    }

    #[inline]
    pub fn at(&self, column: usize) -> Color {
        let (left, right, over) = self.columns[column];
        between(self.line[left], self.line[right], over)
    }
}
