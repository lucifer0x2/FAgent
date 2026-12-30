//! Images, and what is drawn where one or a font is missing.
use crate::color;
use crate::geometry;
use crate::painter::Painter;
use crate::resources::{Image, Stored};
use fagent_layout::{Crop, SceneNode};
use vello_common::kurbo::{Affine, BezPath, Rect};
use vello_common::paint::{self, PaintType};
use vello_common::peniko::{Color, Extend, ImageQuality, ImageSampler};

/// Placeholder colors: `#ffe4e6` behind a missing image, `#9f1239` / `#be123c` ink.
pub(crate) const PLACEHOLDER_BACKGROUND: Color = Color::from_rgba8(0xff, 0xe4, 0xe6, 0xff);
pub(crate) const MISSING_IMAGE_INK: Color = Color::from_rgba8(0x9f, 0x12, 0x39, 0xff);
pub(crate) const MISSING_FONT_INK: Color = Color::from_rgba8(0xbe, 0x12, 0x3c, 0xff);

/// How an image is made to fit a box; always centered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    /// `fit`, once `fill`.
    Stretch,
    Contain,
    Cover,
}

impl Fit {
    fn of(node: &SceneNode) -> Self {
        match node.fit.as_str() {
            "cover" => Self::Cover,
            "contain" => Self::Contain,
            _ => Self::Stretch,
        }
    }
}

/// Where `image`, or the part of it that `crop` selects first (normalized), is drawn in the box
/// `b`, and the paint transform for that. `None` when there is nothing to draw.
pub(crate) fn place(
    image: &Image,
    b: Rect,
    fit: Fit,
    crop: Option<&Crop>,
) -> Option<(Rect, Affine)> {
    let [cx, cy, cw, ch] = crop
        .map_or([0.0, 0.0, 1.0, 1.0], |c| [c.x, c.y, c.width, c.height])
        .map(f64::from);
    let (iw, ih) = (f64::from(image.width), f64::from(image.height));
    let (sw, sh) = (iw * cw, ih * ch);
    if sw <= 0.0 || sh <= 0.0 || b.width() <= 0.0 || b.height() <= 0.0 {
        return None;
    }
    let (fx, fy) = (b.width() / sw, b.height() / sh);
    let (w, h) = match fit {
        Fit::Cover => (sw * fx.max(fy), sh * fx.max(fy)),
        Fit::Contain => (sw * fx.min(fy), sh * fx.min(fy)),
        Fit::Stretch => (b.width(), b.height()),
    };
    let x = b.x0 + (b.width() - w) / 2.0;
    let y = b.y0 + (b.height() - h) / 2.0;
    let at = Affine::translate((x, y))
        * Affine::scale_non_uniform(w / sw, h / sh)
        * Affine::translate((-iw * cx, -ih * cy));
    Some((Rect::new(x, y, x + w, y + h), at))
}

/// `image` as a paint where `at` puts its pixels, and the transform of that; beyond its edges it goes
/// on as `extend` says.
pub(crate) fn brush(image: &Stored, at: Affine, extend: Extend, alpha: f32) -> (PaintType, Affine) {
    let (source, at) = image.source(at);
    let paint = PaintType::Image(paint::Image {
        image: source.clone(),
        sampler: ImageSampler {
            x_extend: extend,
            y_extend: extend,
            // With `Low` the backends choose other texels at scales below 1.
            quality: ImageQuality::Medium,
            alpha,
        },
    });
    (paint, at)
}

/// Clipped to the node's rounded box. Returns the number of layers pushed; none with `direct`.
pub(crate) fn draw<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    path: &BezPath,
    image: &Stored,
    alpha: f32,
    direct: bool,
) -> usize {
    let b = geometry::rect(&n.bounds);
    let Some((shown, at)) = place(&image.image, b, Fit::of(n), n.crop.as_ref()) else {
        return 0;
    };
    if direct {
        p.push_clip_path(path);
    } else {
        p.push_clip_layer(path);
    }
    let (paint, at) = brush(image, at, Extend::Pad, alpha);
    p.set_paint(paint);
    p.set_paint_transform(at);
    p.fill_rect(&shown);
    p.reset_paint_transform();
    if direct {
        p.pop_clip();
    } else {
        p.pop_layer();
    }
    usize::from(!direct)
}

/// "MISSING FONT/IMAGE" in a 3x5 bitmap alphabet, as the other painters draw it.
/// `path` is that of the node's box.
pub(crate) fn placeholder<P: Painter>(p: &mut P, n: &SceneNode, path: &BezPath, alpha: f32) {
    let image = n.kind == "image";
    let b = geometry::rect(&n.bounds);
    if image {
        if let Some(c) = color::solid_color(Some(PLACEHOLDER_BACKGROUND), alpha) {
            p.set_paint(c.into());
            match geometry::corners(n).is_smooth() {
                true => p.fill_path(path),
                // Square also where the image will be round, as the other painters have it.
                false => p.fill_rect(&b),
            }
        }
    }
    let (label, ink) = if image {
        (MISSING_IMAGE, MISSING_IMAGE_INK)
    } else {
        (MISSING_FONT, MISSING_FONT_INK)
    };
    let Some(c) = color::solid_color(Some(ink), alpha) else {
        return;
    };
    p.set_paint(c.into());
    for (i, ch) in label.chars().enumerate() {
        for (y, row) in bits(ch).iter().enumerate() {
            for x in 0..3 {
                if row & (1 << (2 - x)) != 0 {
                    let x0 = b.x0 + 4.0 + i as f64 * 8.0 + f64::from(x) * 2.0;
                    let y0 = b.y0 + 4.0 + y as f64 * 2.0;
                    p.fill_rect(&Rect::new(x0, y0, x0 + 2.0, y0 + 2.0));
                }
            }
        }
    }
}

const MISSING_IMAGE: &str = "MISSING IMAGE";
const MISSING_FONT: &str = "MISSING FONT";

/// Scene-px box of the placeholder label a text or image node draws when its font or
/// image is missing (2 px cells, 8 px per character, from 4 px inside the top left).
pub(crate) fn placeholder_box(n: &SceneNode) -> Option<Rect> {
    let label = match n.kind.as_str() {
        "image" => MISSING_IMAGE,
        "text" => MISSING_FONT,
        _ => return None,
    };
    let b = geometry::rect(&n.bounds);
    let chars = label.chars().count() as f64;
    Some(Rect::new(
        b.x0 + 4.0,
        b.y0 + 4.0,
        b.x0 + 8.0 * chars + 2.0,
        b.y0 + 14.0,
    ))
}

fn bits(c: char) -> [u8; 5] {
    match c {
        'M' => [5, 7, 7, 5, 5],
        'I' => [7, 2, 2, 2, 7],
        'S' => [7, 4, 7, 1, 7],
        'N' => [5, 7, 7, 7, 5],
        'G' => [7, 4, 5, 5, 7],
        'F' => [7, 4, 6, 4, 4],
        'O' => [7, 5, 5, 5, 7],
        'T' => [7, 2, 2, 2, 2],
        'A' => [2, 5, 7, 5, 5],
        'E' => [7, 4, 6, 4, 7],
        _ => [0; 5],
    }
}
