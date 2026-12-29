//! A layer moved by noise, as SVG's `feTurbulence` (`fractalNoise`) and `feDisplacementMap` do it:
//! the same algorithm and numbers, so that the HTML preview and SVG files, which use those, have the
//! same edges.
use std::sync::OnceLock;

/// Of `feTurbulence`: each octave has bumps half as large as the one before, and half as strong.
pub const OCTAVES: u32 = 3;

const SIZE: usize = 256;

/// The tables of Perlin noise that SVG prescribes, for seed 0 and the first two channels.
struct Lattice {
    selector: [u8; SIZE],
    gradient: [[[f64; 2]; SIZE]; 2],
}

impl Lattice {
    fn get() -> &'static Self {
        static LATTICE: OnceLock<Box<Lattice>> = OnceLock::new();
        LATTICE.get_or_init(|| Box::new(Self::new()))
    }

    fn new() -> Self {
        // Park and Miller's generator, begun with 1: SVG takes that for a seed of 0.
        let mut seed: i64 = 1;
        let mut random = || {
            seed = seed * 16807 % 2_147_483_647;
            seed as usize
        };
        let mut gradient = [[[0.0; 2]; SIZE]; 2];
        for place in gradient.iter_mut().flatten() {
            let mut part = || ((random() % (2 * SIZE)) as f64 - SIZE as f64) / SIZE as f64;
            let (x, y) = (part(), part());
            let length = (x * x + y * y).sqrt();
            *place = [x / length, y / length];
        }
        // Those of blue and alpha, which move nothing.
        for _ in 0..2 * 2 * SIZE {
            random();
        }
        let mut selector: [u8; SIZE] = std::array::from_fn(|i| i as u8);
        for i in (1..SIZE).rev() {
            selector.swap(i, random() % SIZE);
        }
        Self { selector, gradient }
    }

    /// Two channels of noise at `(x, y)`, each -1 to 1.
    fn noise(&self, x: f64, y: f64) -> [f64; 2] {
        // Far from 0 on the positive side, where whole numbers are cut off.
        let (x, y) = (x + 4096.0, y + 4096.0);
        let (left, top) = (x as usize, y as usize);
        let (rx, ry) = (x - left as f64, y - top as f64);
        let select = |i: usize| usize::from(self.selector[i % SIZE]);
        let (i, j) = (select(left), select(left + 1));
        let corners = [i + top, j + top, i + top + 1, j + top + 1].map(select);
        let curve = |t: f64| t * t * (3.0 - 2.0 * t);
        let between = |t: f64, a: f64, b: f64| a + t * (b - a);
        let (sx, sy) = (curve(rx), curve(ry));
        self.gradient.each_ref().map(|gradient| {
            let at = |corner: usize, x: f64, y: f64| {
                let [gx, gy] = gradient[corners[corner]];
                x * gx + y * gy
            };
            let above = between(sx, at(0, rx, ry), at(1, rx - 1.0, ry));
            let below = between(sx, at(2, rx, ry - 1.0), at(3, rx - 1.0, ry - 1.0));
            between(sy, above, below)
        })
    }

    /// How far the point at `(x, y)` is moved, in parts of the largest way: -1 to 1.
    fn moved(&self, x: f64, y: f64) -> [f64; 2] {
        let mut sum = [0.0; 2];
        let mut octave = 1.0;
        for _ in 0..OCTAVES {
            let noise = self.noise(x * octave, y * octave);
            sum = std::array::from_fn(|k| sum[k] + noise[k] / octave);
            octave *= 2.0;
        }
        // `fractalNoise` is half of it around one half, which is what does not move.
        sum.map(|v| v.clamp(-1.0, 1.0))
    }
}

/// `baseFrequency` for bumps of `size` px.
pub fn frequency(size: f64) -> f64 {
    0.5 / size
}

/// Where the pixels of a picture are: that of its first one from the node's corner, and its size, px.
#[derive(Clone, Copy, Debug)]
pub(super) struct Grid {
    pub from: [f64; 2],
    pub pixel: [f64; 2],
}

impl Grid {
    /// The middle of a pixel.
    pub fn at(&self, column: usize, row: usize) -> [f64; 2] {
        let middle = |k: usize, i: usize| self.from[k] + (i as f64 + 0.5) * self.pixel[k];
        [middle(0, column), middle(1, row)]
    }
}

/// Side of the squares of pixels that are looked at as one.
const SQUARE: usize = 16;

/// Of every square of `rgba`, by row, its color when all that may get into it has that one too: most of
/// a layer is of one color, and nothing changes there. Beyond the picture there is nothing.
fn still(rgba: &[[u8; 4]], width: usize, reach: [f64; 2]) -> Vec<Option<[u8; 4]>> {
    let height = rgba.len() / width;
    let (columns, rows) = (width.div_ceil(SQUARE), height.div_ceil(SQUARE));
    let even: Vec<Option<[u8; 4]>> = (0..columns * rows)
        .map(|i| {
            let (x, y) = (i % columns * SQUARE, i / columns * SQUARE);
            let first = rgba[y * width + x];
            let line = |y: usize| &rgba[y * width + x..][..SQUARE.min(width - x)];
            let mut lines = (y..height.min(y + SQUARE)).map(line);
            lines
                .all(|line| line.iter().all(|pixel| *pixel == first))
                .then_some(first)
        })
        .collect();
    let around = reach.map(|reach| ((reach + 2.0) / SQUARE as f64).ceil() as isize);
    let at = |column: isize, row: isize| {
        let inside = (0..columns as isize).contains(&column) && (0..rows as isize).contains(&row);
        match inside {
            true => even[row as usize * columns + column as usize],
            false => Some([0; 4]),
        }
    };
    let same = |i: usize| {
        let color = even[i]?;
        let (column, row) = ((i % columns) as isize, (i / columns) as isize);
        let mut near = (row - around[1]..=row + around[1])
            .flat_map(|y| (column - around[0]..=column + around[0]).map(move |x| (x, y)));
        near.all(|(x, y)| at(x, y) == Some(color)).then_some(color)
    };
    (0..even.len()).map(same).collect()
}

/// Premultiplied `rgba`, `width` pixels wide, with every point from up to `radius` px away.
pub(super) fn rough(rgba: &[u8], width: usize, grid: Grid, size: f64, radius: f64) -> Vec<u8> {
    let lattice = Lattice::get();
    let height = rgba.len() / 4 / width;
    let (frequency, reach) = (frequency(size), grid.pixel.map(|pixel| radius / pixel));
    let pixel = |column: i64, row: i64| -> [f64; 4] {
        let inside = (0..width as i64).contains(&column) && (0..height as i64).contains(&row);
        if !inside {
            return [0.0; 4];
        }
        let i = (row as usize * width + column as usize) * 4;
        std::array::from_fn(|k| f64::from(rgba[i + k]))
    };
    let still = still(rgba.as_chunks::<4>().0, width, reach);
    let mut out = Vec::with_capacity(rgba.len());
    for row in 0..height {
        let squares = &still[row / SQUARE * width.div_ceil(SQUARE)..];
        for column in 0..width {
            if let Some(color) = squares[column / SQUARE] {
                out.extend_from_slice(&color);
                continue;
            }
            let [x, y] = grid.at(column, row);
            let [dx, dy] = lattice.moved(x * frequency, y * frequency);
            let (x, y) = (column as f64 + dx * reach[0], row as f64 + dy * reach[1]);
            let (left, top) = (x.floor(), y.floor());
            let (rx, ry) = (x - left, y - top);
            let (left, top) = (left as i64, top as i64);
            let line = |row: i64| {
                let (a, b) = (pixel(left, row), pixel(left + 1, row));
                std::array::from_fn::<f64, 4, _>(|k| a[k] + (b[k] - a[k]) * rx)
            };
            let (above, below) = (line(top), line(top + 1));
            out.extend(
                above
                    .iter()
                    .zip(below)
                    .map(|(a, b)| (a + (b - a) * ry + 0.5) as u8),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers of the reference code in the specification, which it gives for no picture.
    #[test]
    fn noise_is_none_on_the_lattice_and_even_around_it() {
        let lattice = Lattice::get();
        assert_eq!(lattice.noise(3.0, -7.0), [0.0; 2]);
        let (mut sum, mut most) = ([0.0; 2], 0.0_f64);
        for i in 0..100 * 100 {
            let at = |i: u32| f64::from(i) * 0.37 - 11.0;
            let moved = lattice.moved(at(i % 100), at(i / 100));
            sum = std::array::from_fn(|k| sum[k] + moved[k]);
            most = moved.iter().fold(most, |most, v| most.max(v.abs()));
        }
        assert!(sum.iter().all(|sum| sum.abs() < 200.0), "{sum:?}");
        assert!(most > 0.6 && most <= 1.0, "{most}");
    }

    #[test]
    fn nothing_is_moved_further_than_the_radius() {
        // A dot of one color in the middle of 64 × 64.
        let (side, dot) = (64, 24..40);
        let rgba: Vec<u8> = (0..side * side)
            .flat_map(|i| {
                let within = dot.contains(&(i % side)) && dot.contains(&(i / side));
                [if within { 255 } else { 0 }; 4]
            })
            .collect();
        let grid = Grid {
            from: [0.0; 2],
            pixel: [0.5; 2],
        };
        // 4 px are 8 pixels.
        let out = rough(&rgba, side, grid, 3.0, 4.0);
        assert_ne!(out, rgba);
        for (i, pixel) in out.as_chunks::<4>().0.iter().enumerate() {
            let far =
                |at: usize| (dot.start.saturating_sub(at)).max(at.saturating_sub(dot.end - 1));
            let (x, y) = (i % side, i / side);
            if far(x) > 9 || far(y) > 9 {
                assert_eq!(pixel, &[0; 4], "{x}, {y}");
            }
        }
        assert_eq!(rough(&rgba, side, grid, 3.0, 0.0), rgba);

        // On a ramp every pixel says how far away it comes from.
        let ramp: Vec<u8> = (0..side * side)
            .flat_map(|i| [4 * (i % side) as u8; 4])
            .collect();
        let out = rough(&ramp, side, grid, 3.0, 4.0);
        let inner = |i: usize| (9..55).contains(&(i % side)) && (9..55).contains(&(i / side));
        for i in (0..side * side).filter(|i| inner(*i)) {
            let [x, y] = grid.at(i % side, i / side).map(|v| v * frequency(3.0));
            let [moved, _] = Lattice::get().moved(x, y);
            let expected = 4.0 * ((i % side) as f64 + 8.0 * moved);
            assert!((f64::from(out[i * 4]) - expected).abs() <= 0.51, "{i}");
        }
    }

    /// Where nothing changes nothing is worked out, and that shows nowhere.
    #[test]
    fn what_is_still_is_what_would_come_out() {
        let (width, height) = (200, 150);
        let color = |x: usize, y: usize| match () {
            () if x < 90 && y < 100 => [200, 0, 0, 255],
            () if y > 120 => [0; 4],
            () if (x + y) % 40 < 4 => [10, 20, 30, 80],
            () => [0, 90, 0, 255],
        };
        let pixels = (0..width * height).map(|i| color(i % width, i / width));
        let rgba: Vec<u8> = pixels.flatten().collect();
        let grid = Grid {
            from: [-9.0, 4.0],
            pixel: [0.5; 2],
        };
        let found = still(rgba.as_chunks::<4>().0, width, [6.0; 2]);
        assert!(found.iter().flatten().count() > 10, "{found:?}");
        let out = rough(&rgba, width, grid, 3.0, 3.0);
        // One pixel of another color, and nothing is still.
        let mut other = rgba.clone();
        for i in (0..width * height).step_by(5) {
            other[i * 4 + 3] ^= 1;
        }
        assert!(still(other.as_chunks::<4>().0, width, [6.0; 2])
            .iter()
            .all(Option::is_none));
        let worked = rough(&other, width, grid, 3.0, 3.0);
        assert!(out.iter().zip(&worked).all(|(a, b)| a.abs_diff(*b) <= 1));
    }
}
