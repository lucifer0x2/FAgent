//! Images for `--compare` (`compare.rs`): renders composited over the viewer's board
//! background, PNG files, pixel differences and the contact sheet (per variant an overview,
//! a 1:1 crop and where it differs from full detail).
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

/// The viewer's board background (`web/src/canvas.css`).
pub const BOARD: [u8; 3] = [0xed, 0xf0, 0xf3];
const SHEET: [u8; 3] = [0xff, 0xff, 0xff];
const DIFF_NONE: [u8; 3] = [0x18, 0x18, 0x18];
/// One tile of the contact sheet, px.
pub const TILE: (usize, usize) = (960, 600);
const GAP: usize = 16;

/// An opaque RGB8 image.
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
}

impl Image {
    pub fn new(w: usize, h: usize, fill: [u8; 3]) -> Self {
        Self {
            w,
            h,
            rgb: fill.repeat(w * h),
        }
    }

    /// Straight RGBA8 composited source-over on the board background.
    pub fn over_board(rgba: &[u8], w: usize, h: usize) -> Self {
        let mut rgb = Vec::with_capacity(w * h * 3);
        for px in rgba.as_chunks::<4>().0 {
            let a = u32::from(px[3]);
            for (c, bg) in px[..3].iter().zip(BOARD) {
                let v = (u32::from(*c) * a + u32::from(bg) * (255 - a) + 127) / 255;
                rgb.push(v as u8);
            }
        }
        Self { w, h, rgb }
    }

    /// The `w` × `h` region whose top left is `(x, y)` (clamped to the image).
    pub fn crop(&self, x: usize, y: usize, w: usize, h: usize) -> Self {
        let (w, h) = (w.min(self.w - x), h.min(self.h - y));
        let mut rgb = Vec::with_capacity(w * h * 3);
        for row in y..y + h {
            let start = (row * self.w + x) * 3;
            rgb.extend_from_slice(&self.rgb[start..start + w * 3]);
        }
        Self { w, h, rgb }
    }

    /// Scaled down to fit `w` × `h` (aspect kept); `max` pools by the largest value per
    /// channel (difference maps keep isolated pixels), otherwise by the box average.
    pub fn fit(&self, w: usize, h: usize, max: bool) -> Self {
        let f = (self.w as f64 / w as f64)
            .max(self.h as f64 / h as f64)
            .max(1.0);
        let (ow, oh) = (
            ((self.w as f64 / f) as usize).max(1),
            ((self.h as f64 / f) as usize).max(1),
        );
        let span = |i: usize, len: usize| {
            let a = (i as f64 * f) as usize;
            (a, (((i + 1) as f64 * f) as usize).clamp(a + 1, len))
        };
        let mut out = Self::new(ow, oh, [0; 3]);
        for oy in 0..oh {
            let (y0, y1) = span(oy, self.h);
            for ox in 0..ow {
                let (x0, x1) = span(ox, self.w);
                let mut acc = [0u32; 3];
                for y in y0..y1 {
                    for x in x0..x1 {
                        let s = &self.rgb[(y * self.w + x) * 3..][..3];
                        for (a, v) in acc.iter_mut().zip(s) {
                            *a = if max {
                                (*a).max(u32::from(*v))
                            } else {
                                *a + u32::from(*v)
                            };
                        }
                    }
                }
                let n = if max {
                    1
                } else {
                    ((y1 - y0) * (x1 - x0)) as u32
                };
                let d = &mut out.rgb[(oy * ow + ox) * 3..][..3];
                for (d, a) in d.iter_mut().zip(acc) {
                    *d = ((a + n / 2) / n) as u8;
                }
            }
        }
        out
    }

    /// Copies `src` with its top left at `(x, y)` (clipped to this image).
    pub fn blit(&mut self, src: &Image, x: usize, y: usize) {
        let w = src.w.min(self.w.saturating_sub(x));
        for row in 0..src.h.min(self.h.saturating_sub(y)) {
            let d = ((y + row) * self.w + x) * 3;
            let s = row * src.w * 3;
            self.rgb[d..d + w * 3].copy_from_slice(&src.rgb[s..s + w * 3]);
        }
    }

    pub fn write_png(&self, path: &Path) {
        let file = File::create(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut encoder = png::Encoder::new(BufWriter::new(file), self.w as u32, self.h as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(&self.rgb).expect("png data");
        // `finish` writes the end chunk and flushes; `Drop` would swallow those errors.
        writer.finish().expect("png finish");
    }
}

/// Pixel difference of two straight RGBA8 images of the same size.
#[derive(Clone, Copy, Debug, Default)]
pub struct Diff {
    /// Mean |Δ| over every RGBA channel byte, 0–255.
    pub mean_abs: f64,
    /// Pixels with any channel different, %.
    pub changed_pct: f64,
    /// Pixels with some channel off by more than 8, %.
    pub changed_gt8_pct: f64,
    pub max: u8,
}

pub fn diff(a: &[u8], b: &[u8]) -> Diff {
    assert_eq!(a.len(), b.len(), "same size");
    let (mut sum, mut changed, mut gt8, mut max) = (0u64, 0u64, 0u64, 0u8);
    for (p, q) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        let d = p.iter().zip(q).map(|(x, y)| x.abs_diff(*y));
        let (s, m) = d.fold((0u64, 0u8), |(s, m), v| (s + u64::from(v), m.max(v)));
        sum += s;
        changed += u64::from(m > 0);
        gt8 += u64::from(m > 8);
        max = max.max(m);
    }
    let pixels = (a.len() / 4) as f64;
    Diff {
        mean_abs: sum as f64 / a.len() as f64,
        changed_pct: 100.0 * changed as f64 / pixels,
        changed_gt8_pct: 100.0 * gt8 as f64 / pixels,
        max,
    }
}

/// Where `b` differs from `a`: dark where equal, red from 64 + 4 × the largest channel |Δ|.
pub fn diff_map(a: &[u8], b: &[u8], w: usize, h: usize) -> Image {
    let mut out = Image::new(w, h, DIFF_NONE);
    for (i, (p, q)) in a
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .enumerate()
    {
        let m = p
            .iter()
            .zip(q)
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0);
        if m > 0 {
            let v = (64 + 4 * u32::from(m)).min(255) as u8;
            out.rgb[i * 3..i * 3 + 3].copy_from_slice(&[v, v / 6, v / 6]);
        }
    }
    out
}

/// One column of the contact sheet.
pub struct Column<'a> {
    pub image: &'a Image,
    /// `None` for the full-detail column itself.
    pub diff: Option<&'a Image>,
}

/// Columns side by side; rows: the whole view scaled down, a 1:1 crop at the view's
/// center, and where the variant differs from full detail (max-pooled to the tile).
pub fn contact_sheet(columns: &[Column<'_>]) -> Image {
    let (tw, th) = TILE;
    let mut sheet = Image::new(
        GAP + columns.len() * (tw + GAP),
        GAP + 3 * (th + GAP),
        SHEET,
    );
    for (c, column) in columns.iter().enumerate() {
        let x = GAP + c * (tw + GAP);
        let image = column.image;
        let row = |r: usize| GAP + r * (th + GAP);
        sheet.blit(&image.fit(tw, th, false), x, row(0));
        let (cx, cy) = (
            image.w.saturating_sub(tw) / 2,
            image.h.saturating_sub(th) / 2,
        );
        sheet.blit(&image.crop(cx, cy, tw, th), x, row(1));
        let map = match column.diff {
            Some(d) => d.fit(tw, th, true),
            None => Image::new(tw, th, DIFF_NONE),
        };
        sheet.blit(&map, x, row(2));
    }
    sheet
}
