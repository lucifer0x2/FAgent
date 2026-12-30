//! A layer as dots or in few colors. Both keep its shape: how much of it there is at a pixel stays,
//! and only its color changes, to that of a dot or a square, which come from the mean color of the
//! layer there.
use super::texture::Grid;
use crate::lod::premul;
use vello_common::peniko::Color;

/// Sums of premultiplied pixels over cells of a grid.
struct Cells {
    /// The first column and row.
    first: [i64; 2],
    columns: usize,
    sums: Vec<[f32; 4]>,
}

impl Cells {
    /// `cell` says in which one a place is; the cells of the four `corners` are the outermost ones.
    fn over(corners: impl Iterator<Item = [i64; 2]>) -> Self {
        let (mut first, mut last) = ([i64::MAX; 2], [i64::MIN; 2]);
        for corner in corners {
            for k in 0..2 {
                first[k] = first[k].min(corner[k] - 1);
                last[k] = last[k].max(corner[k] + 1);
            }
        }
        let [columns, rows] = [0, 1].map(|k| (last[k] - first[k] + 1) as usize);
        Self {
            first,
            columns,
            sums: vec![[0.0; 4]; columns * rows],
        }
    }

    fn index(&self, [column, row]: [i64; 2]) -> usize {
        (row - self.first[1]) as usize * self.columns + (column - self.first[0]) as usize
    }

    fn add(&mut self, cell: [i64; 2], pixel: &[u8]) {
        let i = self.index(cell);
        for (sum, value) in self.sums[i].iter_mut().zip(pixel) {
            *sum += f32::from(*value);
        }
    }

    /// The mean color of what is in `cell`, 0 to 1 each; `None` when there is nothing.
    fn color(&self, cell: [i64; 2]) -> Option<[f32; 3]> {
        let [r, g, b, a] = self.sums[self.index(cell)];
        (a > 0.0).then(|| [r, g, b].map(|v| (v / a).min(1.0)))
    }
}

/// How light a color looks.
fn lightness([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// For every pixel, its place and value.
fn pixels(rgba: &[u8], width: usize, grid: Grid) -> impl Iterator<Item = ([f64; 2], &[u8; 4])> {
    let pixels = rgba.as_chunks::<4>().0.iter().enumerate();
    pixels.map(move |(i, pixel)| (grid.at(i % width, i / width), pixel))
}

fn corners(width: usize, height: usize, grid: Grid) -> [[f64; 2]; 4] {
    let (right, bottom) = (width - 1, height - 1);
    [(0, 0), (right, 0), (0, bottom), (right, bottom)].map(|(x, y)| grid.at(x, y))
}

/// The least px a cell has: about one and a half pixels, or there would be more cells than those.
fn least(size: f64, grid: Grid) -> f64 {
    size.max(1.5 * grid.pixel[0].max(grid.pixel[1]))
}

/// Of a dot, in parts of the way to the next one, that covers `dark` (0 to 1) of its place. Dots that
/// touch go on growing until they leave nothing.
fn radius(dark: f32) -> f32 {
    use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_4, PI};
    match dark {
        ..=FRAC_PI_4 => (dark.max(0.0) / PI).sqrt(),
        _ => 0.5 + ((dark - FRAC_PI_4) / (1.0 - FRAC_PI_4)).powi(2) * (FRAC_1_SQRT_2 - 0.5),
    }
}

/// Dots on a grid turned by 45°, `size` px from one to the next, which cover as much as it is dark there:
/// see [`radius`].
pub(super) fn halftone(
    rgba: &[u8],
    width: usize,
    grid: Grid,
    size: f64,
    [dot, between]: [Option<Color>; 2],
) -> Vec<u8> {
    let size = least(size, grid);
    let turned = |[x, y]: [f64; 2]| {
        let by = std::f64::consts::FRAC_1_SQRT_2 / size;
        [(x + y) * by, (y - x) * by]
    };
    let nearest = |at: [f64; 2]| at.map(|v| (v + 0.5).floor() as i64);
    let ends = corners(width, rgba.len() / 4 / width, grid);
    let mut cells = Cells::over(ends.iter().map(|&at| nearest(turned(at))));
    for (at, pixel) in pixels(rgba, width, grid) {
        cells.add(nearest(turned(at)), pixel);
    }
    // Of every dot its radius, in parts of `size`, and its color.
    let dots: Vec<Option<(f32, [f32; 4])>> = (0..cells.sums.len())
        .map(|i| {
            let (column, row) = (i % cells.columns, i / cells.columns);
            let cell = [column as i64 + cells.first[0], row as i64 + cells.first[1]];
            let color = cells.color(cell)?;
            let radius = radius(1.0 - lightness(color));
            let [r, g, b] = color;
            Some((radius, dot.map_or([r, g, b, 1.0], premul)))
        })
        .collect();
    let ground = between.map_or([0.0; 4], premul);
    let pixel = (grid.pixel[0].max(grid.pixel[1]) / size) as f32;
    let mut out = Vec::with_capacity(rgba.len());
    for (at, from) in pixels(rgba, width, grid) {
        if from[3] == 0 {
            out.extend([0; 4]);
            continue;
        }
        let at = turned(at);
        let near = at.map(|v| v.floor() as i64);
        let (mut covered, mut color) = (0.0, [0.0; 4]);
        for [dx, dy] in [[0, 0], [1, 0], [0, 1], [1, 1]] {
            let cell = [near[0] + dx, near[1] + dy];
            let Some((radius, own)) = dots[cells.index(cell)] else {
                continue;
            };
            let (x, y) = (at[0] - cell[0] as f64, at[1] - cell[1] as f64);
            let away = (x * x + y * y).sqrt() as f32;
            // One smaller than a pixel is that much fainter.
            let most = (3.0 * (radius / pixel).powi(2)).min(1.0);
            let share = ((radius - away) / pixel + 0.5).clamp(0.0, most);
            covered += share;
            for (sum, value) in color.iter_mut().zip(own) {
                *sum += share * value;
            }
        }
        // Two that meet are not darker there.
        let less = if covered > 1.0 { 1.0 / covered } else { 1.0 };
        let left = (1.0_f32 - covered).max(0.0);
        let there = f32::from(from[3]);
        out.extend((0..4).map(|k| ((color[k] * less + ground[k] * left) * there + 0.5) as u8));
    }
    out
}

/// Bayer's order of the pixels in a square of 8 × 8: how many are lit before that one.
fn order(column: i64, row: i64) -> u32 {
    let (x, y) = (column as u32 & 7, row as u32 & 7);
    // From the lowest bits, which count most, to the highest.
    (0..3).fold(0, |sum, bit| {
        let (x, y) = (x >> bit & 1, y >> bit & 1);
        sum * 4 + ((x ^ y) * 2 + y)
    })
}

/// Squares of `size` px, each of one of `colors`, which are from dark to light: of the two that are
/// closest to how light the layer is there, the lighter one as often as it is closer to that. Without
/// `colors` that is done with each channel, which is 0 or full then.
pub(super) fn dither(
    rgba: &[u8],
    width: usize,
    grid: Grid,
    size: f64,
    colors: &[Color],
) -> Vec<u8> {
    let size = least(size, grid);
    let cell = |at: [f64; 2]| at.map(|v| (v / size).floor() as i64);
    let ends = corners(width, rgba.len() / 4 / width, grid);
    let mut cells = Cells::over(ends.iter().map(|&at| cell(at)));
    for (at, pixel) in pixels(rgba, width, grid) {
        cells.add(cell(at), pixel);
    }
    let colors: Vec<[f32; 4]> = colors.iter().map(|c| premul(*c)).collect();
    let squares: Vec<[f32; 4]> = (0..cells.sums.len())
        .map(|i| {
            let (column, row) = (i % cells.columns, i / cells.columns);
            let at = [column as i64 + cells.first[0], row as i64 + cells.first[1]];
            let Some(color) = cells.color(at) else {
                return [0.0; 4];
            };
            let limit = (order(at[0], at[1]) as f32 + 0.5) / 64.0;
            if colors.is_empty() {
                let [r, g, b] = color.map(|v| f32::from(u8::from(v > limit)));
                return [r, g, b, 1.0];
            }
            let place = lightness(color) * (colors.len() - 1) as f32;
            let below = place.floor();
            let next = usize::from(place - below > limit);
            colors[(below as usize + next).min(colors.len() - 1)]
        })
        .collect();
    let mut out = Vec::with_capacity(rgba.len());
    for (at, from) in pixels(rgba, width, grid) {
        let color = squares[cells.index(cell(at))];
        out.extend(color.map(|v| (v * f32::from(from[3]) + 0.5) as u8));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color;

    const GRID: Grid = Grid {
        from: [0.0; 2],
        pixel: [0.5; 2],
    };

    fn even(gray: u8, alpha: u8) -> Vec<u8> {
        let value = (u32::from(gray) * u32::from(alpha) / 255) as u8;
        [value, value, value, alpha].repeat(128 * 128)
    }

    fn mean(rgba: &[u8], channel: usize) -> f32 {
        let values = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| f32::from(p[channel]));
        values.sum::<f32>() / (rgba.len() / 4) as f32
    }

    #[test]
    fn every_square_of_the_order_comes_once() {
        let mut found: Vec<u32> = (0..64).map(|i| order(i % 8, i / 8)).collect();
        assert_eq!(&found[..2], [0, 32], "neighbors are far apart in it");
        found.sort_unstable();
        assert!(found.iter().copied().eq(0..64));
        assert_eq!(order(-8, 9), order(0, 1));
        // Those of a square of 2 × 2 are the ends of its diagonals, one after the other.
        assert_eq!([order(1, 1), order(1, 0), order(0, 1)], [16, 32, 48]);
    }

    #[test]
    fn a_dither_is_as_light_as_the_layer() {
        let colors = ["#000", "#fff"].map(|c| color::parse(c).unwrap());
        let three = ["#000", "#808080", "#fff"].map(|c| color::parse(c).unwrap());
        for gray in [0, 40, 128, 200, 255] {
            for palette in [&colors[..], &three[..], &[]] {
                let out = dither(&even(gray, 255), 128, GRID, 2.0, palette);
                let apart = (mean(&out, 0) - f32::from(gray)).abs();
                assert!(apart < 4.5, "{gray}, {}: {apart}", palette.len());
                assert!(out.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            }
        }
    }

    #[test]
    fn dots_grow_where_it_is_darker_and_cover_black() {
        let ink = [color::parse("#000"), None];
        let covered = |gray| mean(&halftone(&even(gray, 255), 128, GRID, 6.0, ink), 3) / 255.0;
        assert!(covered(255) < 0.001 && covered(0) > 0.999, "{}", covered(0));
        for gray in [230, 200, 128, 60, 20] {
            let apart = covered(gray) - (1.0 - f32::from(gray) / 255.0);
            assert!(apart.abs() < 0.04, "{gray}: {apart}");
        }
        // Of their own color on nothing, or on a color.
        let out = halftone(&even(100, 255), 128, GRID, 6.0, [None; 2]);
        let dots = out.as_chunks::<4>().0.iter().filter(|p| p[3] == 255);
        assert!(dots.clone().count() > 5000 && dots.clone().all(|p| p[0].abs_diff(100) < 2));
        let paper = [color::parse("#000"), color::parse("#ff0000")];
        let out = halftone(&even(100, 255), 128, GRID, 6.0, paper);
        assert!(out
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[3] == 255 && p[1] == 0));
    }

    /// Both keep how much of the layer there is.
    #[test]
    fn the_shape_of_the_layer_stays() {
        let colors = ["#000", "#fff"].map(|c| color::parse(c).unwrap());
        let mut half = even(90, 128);
        half[..128 * 64 * 4].fill(0);
        let all = dither(&half, 128, GRID, 3.0, &colors);
        let dots = halftone(&half, 128, GRID, 5.0, colors.map(Some));
        for out in [all, dots] {
            let mut pixels = out.as_chunks::<4>().0.iter().zip(half.as_chunks::<4>().0);
            assert!(pixels.all(|(out, from)| out[3].abs_diff(from[3]) <= 1));
        }
    }
}
