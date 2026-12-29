//! An image as a brush, placed like an image node's or repeated.
use super::Brush;
use crate::image::{self, Fit};
use crate::resources::Image;
use fagent_layout::{ImagePaint, PaintFit};
use vello_common::kurbo::{Affine, Rect, Shape};
use vello_common::peniko::Extend;

pub(super) fn brush(paint: &ImagePaint, image: &Image, b: Rect, alpha: f32) -> Option<Brush> {
    let fit = match paint.fit {
        PaintFit::Tile => {
            let at = Affine::translate((b.x0, b.y0)) * Affine::scale(paint.scale.into());
            let tiles = image::brush(image, Extend::Repeat, alpha);
            return Some((tiles, at).into());
        }
        PaintFit::Cover => Fit::Cover,
        PaintFit::Contain => Fit::Contain,
        PaintFit::Fit => Fit::Stretch,
    };
    let (shown, at) = image::place(image, b, fit, paint.crop.as_ref())?;
    Some(Brush {
        paint: image::brush(image, Extend::Pad, alpha),
        at,
        // One that fills the box goes on past it, for shapes that do.
        within: (fit == Fit::Contain).then(|| shown.to_path(0.1)),
    })
}
