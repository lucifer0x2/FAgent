//! Images made smaller: for a texture that cannot be larger, and as pixels for pictures, which are
//! small themselves.
use crate::resources::{pixmap_source, Image};
use vello_common::paint::ImageSource;

/// Longest side of an image inside a picture on a board, which has its other pixels on the GPU alone.
const COPY: u32 = 512;

/// The pixels of an image of premultiplied RGBA8 for pictures that show it
/// ([`crate::Resources::add_copy`]). It has the size of the image, whatever that of its pixels is:
/// tiles are as large as in the image itself.
pub fn small_copy(rgba: &[u8], width: u32, height: u32) -> Result<Image, String> {
    let copy = match shrunk(rgba, width, height, COPY) {
        Some((rgba, to_width, to_height)) => pixmap_source(rgba, to_width, to_height)?,
        None => pixmap_source(rgba.to_vec(), width, height)?,
    };
    Ok(copy.stretched(width, height))
}

/// The pixels of `image` averaged down again and again, each time by half: all of its size.
pub(crate) fn halves(image: &Image) -> Vec<Image> {
    let mut all: Vec<Image> = Vec::new();
    loop {
        let last = all.last().unwrap_or(image);
        let ImageSource::Pixmap(pixmap) = &last.source else {
            return all;
        };
        let (width, height) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
        if width.max(height) == 1 {
            return all;
        }
        let (rgba, width, height) = half(pixmap.data_as_u8_slice(), width, height);
        let Ok(half) = pixmap_source(rgba, width, height) else {
            return all;
        };
        all.push(half.stretched(image.width, image.height));
    }
}

/// Premultiplied RGBA8 of half the size, its width and height. No side gets shorter than a pixel.
pub(super) fn half(rgba: &[u8], width: u32, height: u32) -> (Vec<u8>, u32, u32) {
    if !(width.is_multiple_of(2) && height.is_multiple_of(2)) {
        let whole = || (rgba.to_vec(), width, height);
        return shrunk(rgba, width, height, (width.max(height) / 2).max(1)).unwrap_or_else(whole);
    }
    let line = width as usize * 4;
    let mut out = Vec::with_capacity(rgba.len() / 4);
    for two in rgba.chunks_exact(2 * line) {
        let (above, below) = two.split_at(line);
        let pairs = (above.as_chunks::<8>().0.iter()).zip(below.as_chunks::<8>().0);
        for (above, below) in pairs {
            out.extend((0..4).map(|k| {
                let of = |two: &[u8; 8]| u16::from(two[k]) + u16::from(two[k + 4]);
                ((of(above) + of(below) + 2) / 4) as u8
            }));
        }
    }
    (out, width / 2, height / 2)
}

/// An image averaged down so that no side is longer than `most`; `None` when it fits as it is.
pub fn shrunk(rgba: &[u8], width: u32, height: u32, most: u32) -> Option<(Vec<u8>, u32, u32)> {
    let long = width.max(height);
    if long <= most {
        return None;
    }
    let scale = f64::from(most) / f64::from(long);
    let side = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    let (to_width, to_height) = (side(width), side(height));
    let columns = shares(width, to_width);
    let mut out = Vec::with_capacity(to_width as usize * to_height as usize * 4);
    for row in shares(height, to_height) {
        for column in &columns {
            let mut sum = [0.0; 4];
            for &(y, high) in &row {
                let line = &rgba[y * width as usize * 4..];
                for &(x, wide) in column {
                    for (sum, value) in sum.iter_mut().zip(&line[x * 4..]) {
                        *sum += high * wide * f32::from(*value);
                    }
                }
            }
            out.extend(sum.map(|value| value.round() as u8));
        }
    }
    Some((out, to_width, to_height))
}

/// The longest side of an image that is averaged down to `pixels`, or that of the image if it has no more.
pub(crate) fn longest_side(width: u32, height: u32, pixels: f64) -> u32 {
    let own = f64::from(width) * f64::from(height);
    let by = (pixels / own).sqrt().min(1.0);
    ((f64::from(width.max(height)) * by) as u32).max(1)
}

/// For each of `to` pixels in a row, which of the `from` pixels it covers and what share of it
/// each one is.
fn shares(from: u32, to: u32) -> Vec<Vec<(usize, f32)>> {
    let ratio = f64::from(from) / f64::from(to);
    let covered = |index: u32| {
        let (start, end) = (f64::from(index) * ratio, f64::from(index + 1) * ratio);
        (start as u32..(end.ceil() as u32).min(from))
            .map(|at| {
                let part = end.min(f64::from(at + 1)) - start.max(f64::from(at));
                (at as usize, (part / ratio) as f32)
            })
            .collect()
    };
    (0..to).map(covered).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(values: impl IntoIterator<Item = u8>) -> Vec<u8> {
        let pixels = values
            .into_iter()
            .flat_map(|value| [value, value, value, 255]);
        pixels.collect()
    }

    #[test]
    fn an_image_keeps_its_shape_and_its_mean_colors() {
        assert!(shrunk(&gray([0; 64]), 8, 8, 8).is_none());
        // Two pixels of the row become one, and three of them two.
        let half = shrunk(&gray([0, 100, 40, 60, 100, 200, 40, 60]), 4, 2, 2);
        assert_eq!(half.unwrap(), (gray([100, 50]), 2, 1));
        let most = shrunk(&gray([0, 90, 240]), 3, 1, 2);
        assert_eq!(most.unwrap(), (gray([30, 190]), 2, 1));
        // A line stays a line, on either side.
        let line = shrunk(&gray([7; 100]), 1, 100, 30);
        assert_eq!(line.unwrap(), (gray([7; 30]), 1, 30));
    }
}
