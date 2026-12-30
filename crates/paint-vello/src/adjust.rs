//! `adjust` of an image, applied to its pixels: once, after they are decoded and before anything else is
//! done with them. A backend keeps the result like any other image, by its [`image_key`]; so a board, an
//! export and a cover have the same bytes, and nothing of it is left to do while drawing.
//!
//! [`image_key`]: fagent_layout::image_key
#[cfg(feature = "cpu")]
use crate::made::{longest_side, share, Room};
use fagent_layout::{image_of, SceneNode, ADJUST_STEPS};
use std::collections::{BTreeMap, BTreeSet};

/// The images that `nodes` want, by asset: the asset as it is, and one for each way it is adjusted.
pub fn image_keys(nodes: &[SceneNode]) -> BTreeMap<String, BTreeSet<String>> {
    let mut keys = BTreeMap::<String, BTreeSet<String>>::new();
    for key in nodes.iter().flat_map(SceneNode::images) {
        let of = keys.entry(asset_of(&key).to_owned()).or_default();
        of.insert(key.into_owned());
    }
    keys
}

/// Pixels of all copies of images that there are because one asset is adjusted in several ways, 256 MB: four of the
/// largest image there can be.
#[cfg(feature = "cpu")]
const COPIES: f64 = 64e6;

/// The longest side that an asset of `width` × `height` px may have in all ways but one that it is shown in, for
/// the copies of `assets` to fit into [`COPIES`]: pixels of each, and in how many ways it is shown. The first way
/// of each, by its key, is no copy and has all pixels. If they do not fit, the largest become coarser.
#[cfg(feature = "cpu")]
pub fn copy_side(
    (width, height): (u32, u32),
    assets: impl Iterator<Item = ((u32, u32), usize)>,
) -> u32 {
    longest_side(width, height, share(wants(assets), COPIES))
}

/// Pixels of every copy of `assets`.
#[cfg(feature = "cpu")]
fn wants(assets: impl Iterator<Item = ((u32, u32), usize)>) -> Vec<f64> {
    let wants = assets.flat_map(|((width, height), ways)| {
        let pixels = f64::from(width) * f64::from(height);
        std::iter::repeat_n(pixels, ways.saturating_sub(1))
    });
    wants.collect()
}

/// On a board images come one after the other, and what each copy may have goes in steps.
#[cfg(feature = "cpu")]
impl Room {
    /// Makes room for the copies of `assets`, as [`copy_side`] counts them.
    pub fn fit_copies(&mut self, assets: impl Iterator<Item = ((u32, u32), usize)>) {
        self.fit_in(wants(assets), COPIES);
    }

    /// The longest side that a copy of an asset of `width` × `height` px may have.
    pub fn side(self, (width, height): (u32, u32)) -> u32 {
        longest_side(width, height, self.most())
    }
}

/// The asset whose pixels an image is made of, by its [`fagent_layout::image_key`].
pub fn asset_of(key: &str) -> &str {
    image_of(key).0
}

/// Does to `rgba`, the premultiplied RGBA8 of the asset that `key` names, what `key` says. Alpha stays.
///
/// In two steps of 8 bits, a table for each channel and the matrix, as a browser does it with
/// `feComponentTransfer` and `feColorMatrix`.
pub fn adjust(key: &str, rgba: &mut [u8]) {
    let Some(curves) = image_of(key).1.map(|adjust| adjust.curves()) else {
        return;
    };
    let tables = curves.channels.map(|curve| {
        std::array::from_fn::<f32, 256, _>(|value| {
            let at = value as f32 / 255.0 * ADJUST_STEPS as f32;
            let step = (at as usize).min(ADJUST_STEPS - 1);
            let [from, to] = [curve[step], curve[step + 1]];
            ((from + (at - step as f32) * (to - from)) * 255.0).round()
        })
    });
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let [.., alpha] = *pixel;
        if alpha == 0 {
            continue;
        }
        let of = |channel: usize| {
            let value = u32::from(pixel[channel]);
            let straight = (value * 255 + u32::from(alpha) / 2) / u32::from(alpha);
            tables[channel][straight.min(255) as usize]
        };
        let own = [of(0), of(1), of(2)];
        for (value, [r, g, b]) in pixel.iter_mut().zip(curves.matrix) {
            let straight = (r * own[0] + g * own[1] + b * own[2]).round();
            let straight = straight.clamp(0.0, 255.0) as u16;
            *value = ((straight * u16::from(alpha) + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fagent_layout::{image_key, Adjust};

    fn adjusted(adjust: &Adjust, pixels: &[[u8; 4]]) -> Vec<[u8; 4]> {
        let mut rgba = pixels.as_flattened().to_vec();
        super::adjust(&image_key("a", Some(adjust)), &mut rgba);
        rgba.as_chunks::<4>().0.to_vec()
    }

    /// Every color of a coarse grid, opaque and not.
    fn colors() -> Vec<[u8; 4]> {
        let side = [0, 1, 40, 64, 127, 128, 200, 254, 255_u8];
        let colors = side
            .iter()
            .flat_map(|r| side.map(|g| side.map(|b| [*r, g, b])));
        let colors = colors.flatten();
        colors
            .flat_map(|[r, g, b]| {
                [255, 128, 3, 0].map(|a: u8| {
                    let of = |v: u8| ((u16::from(v) * u16::from(a) + 127) / 255) as u8;
                    [of(r), of(g), of(b), a]
                })
            })
            .collect()
    }

    #[test]
    fn nothing_changes_at_zero_or_without_it() {
        let colors = colors();
        assert_eq!(adjusted(&Adjust::default(), &colors), colors);
        let mut rgba = colors.as_flattened().to_vec();
        super::adjust("a", &mut rgba);
        assert_eq!(rgba.as_chunks::<4>().0, colors);
    }

    /// Against the formulas in full precision, for each slider and all together.
    #[test]
    fn every_pixel_is_the_formula_within_two_steps() {
        let pick = |k: usize, v: f32| {
            let one = |at: usize| if at == k { v } else { 0.0 };
            Adjust {
                exposure: one(0),
                contrast: one(1),
                saturation: one(2),
                temperature: one(3),
                tint: one(4),
                highlights: one(5),
                shadows: one(6),
            }
        };
        let mut all: Vec<Adjust> = (0..7)
            .flat_map(|k| [-1.0, -0.5, 0.5, 1.0].map(|v| pick(k, v)))
            .collect();
        all.push(Adjust {
            exposure: 0.3,
            contrast: 0.4,
            saturation: -0.35,
            temperature: 0.6,
            tint: -0.2,
            highlights: -0.8,
            shadows: 0.7,
        });
        let colors = colors();
        for adjust in all {
            let curves = adjust.curves();
            for (from, to) in colors.iter().zip(adjusted(&adjust, &colors)) {
                assert_eq!(from[3], to[3]);
                let alpha = f32::from(from[3]) / 255.0;
                if from[3] < 128 {
                    continue;
                }
                let curve = |k: usize| {
                    let v = (f32::from(from[k]) / 255.0 / alpha).min(1.0) * ADJUST_STEPS as f32;
                    let step = (v as usize).min(ADJUST_STEPS - 1);
                    let [a, b] = [curves.channels[k][step], curves.channels[k][step + 1]];
                    a + (b - a) * (v - step as f32)
                };
                let own = [curve(0), curve(1), curve(2)];
                for (to, row) in to.iter().zip(curves.matrix) {
                    let sum: f32 = row.iter().zip(own).map(|(m, v)| m * v).sum();
                    let expected = sum.clamp(0.0, 1.0) * alpha * 255.0;
                    let off = (f32::from(*to) - expected).abs();
                    assert!(off <= 2.0, "{adjust:?}: {from:?} to {to}, not {expected}");
                }
            }
        }
    }

    #[test]
    fn copies_share_what_there_is_and_the_first_way_is_none() {
        let photo = (4000, 3000);
        let side = |size, assets: &[((u32, u32), usize)]| copy_side(size, assets.iter().copied());
        // Four of them fit, and many assets that are adjusted in one way each are no copies.
        assert_eq!(side(photo, &[(photo, 5)]), 4000);
        assert_eq!(side(photo, &[(photo, 1); 100]), 4000);
        assert_eq!(side(photo, &[(photo, 0), ((300, 200), 90)]), 4000);
        let pixels = |side: u32| f64::from(side).powi(2) * 0.75;
        for (assets, copies) in [
            (vec![(photo, 41)], 40.0),
            (vec![(photo, 11), ((3000, 4000), 11)], 20.0),
        ] {
            let side = side(photo, &assets);
            let all = copies * pixels(side);
            assert!((63e6..=64e6).contains(&all), "{side}: {all}");
        }
        // Small ones among them keep their pixels.
        let mixed = [(photo, 41), ((300, 200), 91)];
        assert_eq!(side((300, 200), &mixed), 300);
        assert!((1300..1460).contains(&side(photo, &mixed)));
    }

    #[test]
    fn a_color_never_has_more_than_its_alpha() {
        let bright = Adjust {
            exposure: 1.0,
            saturation: 1.0,
            ..Adjust::default()
        };
        let all = adjusted(&bright, &colors());
        assert!(all.iter().all(|[r, g, b, a]| r.max(g).max(b) <= a));
    }
}
