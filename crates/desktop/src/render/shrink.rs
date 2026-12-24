//! Images larger than a texture can be, which decoding allows for long and flat ones.
use fagent_paint_core::DecodedImage;

/// `image` averaged down so that no side is longer than `most`; `None` when it fits as it is.
pub fn to_fit(image: &DecodedImage, most: u32) -> Option<DecodedImage> {
    let long = image.width.max(image.height);
    if long <= most {
        return None;
    }
    let scale = f64::from(most) / f64::from(long);
    let side = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    let (width, height) = (side(image.width), side(image.height));
    let columns = shares(image.width, width);
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for row in shares(image.height, height) {
        for column in &columns {
            let mut sum = [0.0; 4];
            for &(y, high) in &row {
                let line = &image.rgba[y * image.width as usize * 4..];
                for &(x, wide) in column {
                    for (sum, value) in sum.iter_mut().zip(&line[x * 4..]) {
                        *sum += high * wide * f32::from(*value);
                    }
                }
            }
            rgba.extend(sum.map(|value| value.round() as u8));
        }
    }
    Some(DecodedImage {
        width,
        height,
        rgba,
        reversed: image.reversed,
    })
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

    fn gray(width: u32, height: u32, values: impl IntoIterator<Item = u8>) -> DecodedImage {
        let rgba = values
            .into_iter()
            .flat_map(|value| [value, value, value, 255]);
        DecodedImage {
            width,
            height,
            rgba: rgba.collect(),
            reversed: [false; 2],
        }
    }

    #[test]
    fn an_image_keeps_its_shape_and_its_mean_colors() {
        assert!(to_fit(&gray(8, 8, [0; 64]), 8).is_none());
        // Two pixels of the row become one, and three of them two.
        let half = to_fit(&gray(4, 2, [0, 100, 40, 60, 100, 200, 40, 60]), 2).unwrap();
        assert_eq!((half.width, half.height), (2, 1));
        assert_eq!(half.rgba, gray(2, 1, [100, 50]).rgba);
        let most = to_fit(&gray(3, 1, [0, 90, 240]), 2).unwrap();
        assert_eq!(most.rgba, gray(2, 1, [30, 190]).rgba);
        // A line stays a line, on either side.
        let line = to_fit(&gray(1, 100, [7; 100]), 30).unwrap();
        assert_eq!((line.width, line.height), (1, 30));
        assert_eq!(line.rgba, gray(1, 30, [7; 30]).rgba);
    }
}
