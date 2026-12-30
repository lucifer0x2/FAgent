//! Images larger than a texture can be, which decoding allows for long and flat ones.
use fagent_paint_core::DecodedImage;
use fagent_paint_vello::shrunk;

/// `image` averaged down so that no side is longer than `most`; `None` when it fits as it is.
pub fn to_fit(image: &DecodedImage, most: u32) -> Option<DecodedImage> {
    let (rgba, width, height) = shrunk(&image.rgba, image.width, image.height, most)?;
    Some(DecodedImage {
        width,
        height,
        rgba,
        reversed: image.reversed,
    })
}
