//! Pictures of paints that show nothing of the scene: noise and meshes of colors. They have the same
//! bytes on every platform.
use crate::lod::{premul, Premul};
use fagent_layout::MadePaint;
use vello_common::peniko::Color;

/// Premultiplied RGBA8 of a square picture, and its side.
pub(super) type Square = (Vec<u8>, u32);

/// Side of the picture of a mesh.
const MESH: u32 = 256;

/// Grains per side that a tile of noise has at least.
const FEWEST: u32 = 16;

/// Added to every squared distance: the larger, the wider the colors melt.
const SOFTNESS: f64 = 0.04;

/// How many grains a tile of noise has per side, and pixels a grain: two for each px, so that its
/// edges are sharp, as far as the picture stays small. With no more than `most` pixels each grain has fewer, and
/// then the tile is a part of what it would be.
fn grains(size: f64, most: f64) -> (u32, u32) {
    let mut pixels = (2.0 * size).ceil().clamp(1.0, 16.0) as u32;
    let mut count = match pixels {
        1 | 2 => 256,
        3..=8 => 128,
        _ => 64,
    };
    while f64::from(count * pixels).powi(2) > most && count > FEWEST {
        match pixels {
            1 => count /= 2,
            _ => pixels /= 2,
        }
    }
    (count, pixels)
}

/// Pixels of the picture of `paint` when it has as many as are of use.
pub(super) fn pixels(paint: &MadePaint) -> f64 {
    let side = match paint {
        MadePaint::Noise { size, .. } => {
            let (count, pixels) = grains((*size).into(), f64::INFINITY);
            count * pixels
        }
        _ => MESH,
    };
    f64::from(side).powi(2)
}

/// Side in px of a tile of noise with grains of `size` px.
pub(super) fn noise_side(size: f64, most: f64) -> f64 {
    f64::from(grains(size, most).0) * size
}

/// Side in pixels of the smallest picture of that tile: four grains are one pixel, which are not drawn
/// smaller ([`crate::paint::FAINTEST`]).
pub(super) fn noise_smallest(size: f64, most: f64) -> u32 {
    grains(size, most).0 / 2
}

/// Mixes the bits of `v`, so that numbers next to one another have nothing in common.
fn mixed(mut v: u32) -> u32 {
    v ^= v >> 15;
    v = v.wrapping_mul(0x2c1b_3c6d);
    v ^= v >> 12;
    v = v.wrapping_mul(0x297a_2d39);
    v ^ (v >> 15)
}

/// A tile of noise: the grain in column `x` of row `y` is there when `n = m(m(m(seed + 1) + y) ^ x · c)`,
/// a number of 32 bits, is less than `density · 2³²`, and has color `m(n) · colors >> 32`.
pub(super) fn noise(
    size: f64,
    density: f32,
    colors: &[Option<Color>],
    seed: u32,
    most: f64,
) -> Square {
    let (count, pixels) = grains(size, most);
    let side = count * pixels;
    let present = (f64::from(density) * f64::from(u32::MAX) + 0.5) as u64;
    let colors: Vec<[u8; 4]> = colors.iter().map(|c| c.map_or([0; 4], whole)).collect();
    let most = colors.len() as u64;
    let seed = mixed(seed.wrapping_add(1));
    let mut out = Vec::with_capacity((side * side) as usize * 4);
    for y in 0..count {
        let begin = out.len();
        let row = mixed(seed.wrapping_add(y));
        for x in 0..count {
            let n = mixed(row ^ x.wrapping_mul(0x9e37_79b1));
            let color = match u64::from(n) < present || density >= 1.0 {
                true => colors[((u64::from(mixed(n)) * most) >> 32) as usize],
                false => [0; 4],
            };
            (0..pixels).for_each(|_| out.extend_from_slice(&color));
        }
        let line = begin..out.len();
        (1..pixels).for_each(|_| out.extend_from_within(line.clone()));
    }
    (out, side)
}

/// Premultiplied, in whole numbers.
fn whole(color: Color) -> [u8; 4] {
    let [r, g, b, a] = color.to_rgba8().to_u8_array();
    let of = |v: u8| ((u32::from(v) * u32::from(a) + 127) / 255) as u8;
    [of(r), of(g), of(b), a]
}

/// `points` (x, y in parts of the box, and a color) melted into one another: at a place each color
/// counts `1 / (d² + 0.04)²`, where `d` is how far it is, in parts of the box.
pub(super) fn mesh(points: &[(f64, f64, Color)], most: f64) -> Square {
    let points: Vec<(f64, f64, Premul)> = (points.iter())
        .map(|&(x, y, color)| (x, y, premul(color)))
        .collect();
    let side = f64::from(MESH).min(most.sqrt()).max(8.0) as u32;
    let at = |i: u32| (f64::from(i) + 0.5) / f64::from(side);
    let mut out = Vec::with_capacity((side * side) as usize * 4);
    for y in (0..side).map(at) {
        for x in (0..side).map(at) {
            let (mut sum, mut all) = ([0.0; 4], 0.0);
            for (px, py, color) in &points {
                let (dx, dy) = (x - px, y - py);
                let near = dx * dx + dy * dy + SOFTNESS;
                let weight = 1.0 / (near * near);
                all += weight;
                for (sum, value) in sum.iter_mut().zip(color) {
                    *sum += weight * f64::from(*value);
                }
            }
            out.extend(sum.map(|v| (v / all * 255.0 + 0.5) as u8));
        }
    }
    (out, side)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color;

    const ALL: f64 = f64::INFINITY;

    fn fnv(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        })
    }

    fn colors(list: &[&str]) -> Vec<Option<Color>> {
        list.iter().map(|c| color::parse(c)).collect()
    }

    #[test]
    fn a_grain_is_there_as_often_as_wanted_and_has_each_color_as_often() {
        for density in [0.0, 0.1, 0.5, 1.0] {
            let (rgba, side) = noise(
                0.5,
                density,
                &colors(&["#f00", "#0f0", "#0000ff80"]),
                3,
                ALL,
            );
            assert_eq!((side, rgba.len()), (256, 256 * 256 * 4));
            let of = |color: [u8; 4]| {
                let pixels = rgba.as_chunks::<4>().0.iter();
                pixels.filter(|p| **p == color).count() as f32 / 65536.0
            };
            for color in [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 128, 128]] {
                assert!(
                    (of(color) - density / 3.0).abs() < 0.006,
                    "{density}: {}",
                    of(color)
                );
            }
            assert!((of([0; 4]) - (1.0 - density)).abs() < 0.006);
        }
        let seeds = |seed| noise(1.0, 0.5, &colors(&["#000"]), seed, ALL).0;
        assert_eq!(seeds(1), seeds(1));
        assert_ne!(seeds(1), seeds(2));
    }

    /// Grains next to one another, in rows, columns and across, have nothing to do with each other.
    #[test]
    fn grains_do_not_line_up() {
        let (rgba, side) = noise(0.5, 0.5, &colors(&["#000"]), 0, ALL);
        let there = |x: u32, y: u32| rgba[((y % side * side + x % side) * 4 + 3) as usize] > 0;
        for (dx, dy) in [
            (1, 0),
            (0, 1),
            (1, 1),
            (2, 0),
            (0, 2),
            (16, 0),
            (0, 16),
            (3, 5),
        ] {
            let places = (0..side * side).map(|i| (i % side, i / side));
            let same = places.filter(|&(x, y)| there(x, y) == there(x + dx, y + dy));
            let share = same.count() as f32 / (side * side) as f32;
            assert!((share - 0.5).abs() < 0.01, "{dx}, {dy}: {share}");
        }
    }

    /// Whole numbers and basic arithmetic alone, whose results no platform may change.
    #[test]
    fn the_same_paint_has_the_same_bytes_everywhere() {
        let (rgba, _) = noise(2.0, 0.3, &colors(&["#ff8800", "#1234"]), 42, ALL);
        assert_eq!(fnv(&rgba), 18137825501575060677);
        let point = |x, y, c| (x, y, color::parse(c).unwrap());
        let (rgba, side) = mesh(
            &[
                point(0.0, 0.0, "#ff0000"),
                point(1.0, 0.2, "#00ff0080"),
                point(0.4, 1.0, "#0000ff"),
            ],
            ALL,
        );
        assert_eq!(side, 256);
        assert_eq!(fnv(&rgba), 18208837510047667040);
    }

    #[test]
    fn a_mesh_has_each_color_where_it_is() {
        let points = [
            (0.1, 0.1, color::parse("#ff0000").unwrap()),
            (0.9, 0.2, color::parse("#00ff00").unwrap()),
            (0.5, 0.9, color::parse("#0000ff").unwrap()),
        ];
        let (rgba, _) = mesh(&points, ALL);
        for (k, (x, y, _)) in points.iter().enumerate() {
            let i = ((y * 256.0) as usize * 256 + (x * 256.0) as usize) * 4;
            assert!(rgba[i + k] > 235, "{k}: {:?}", &rgba[i..i + 4]);
        }
        assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    }
}
