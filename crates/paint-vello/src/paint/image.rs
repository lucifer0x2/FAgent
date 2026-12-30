//! An image as a brush, placed like an image node's or repeated.
use super::Brush;
use crate::image::{self, Fit};
use crate::resources::Stored;
use fagent_layout::{ImagePaint, PaintFit};
use vello_common::kurbo::{Affine, Rect, Shape};
use vello_common::peniko::Extend;

pub(super) fn brush(paint: &ImagePaint, image: &Stored, b: Rect, alpha: f32) -> Option<Brush> {
    let alpha = alpha * paint.opacity;
    let fit = match paint.fit {
        PaintFit::Tile => {
            let at = Affine::translate((b.x0, b.y0)) * Affine::scale(paint.scale.into());
            return Some(image::brush(image, at, Extend::Repeat, alpha).into());
        }
        PaintFit::Cover => Fit::Cover,
        PaintFit::Contain => Fit::Contain,
        PaintFit::Fit => Fit::Stretch,
    };
    let (shown, at) = image::place(&image.image, b, fit, paint.crop.as_ref())?;
    let (paint, at) = image::brush(image, at, Extend::Pad, alpha);
    Some(Brush {
        paint,
        at,
        // One that fills the box goes on past it, for shapes that do.
        within: (fit == Fit::Contain).then(|| shown.to_path(0.1)),
    })
}
