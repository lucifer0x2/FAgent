//! Text and image elements of one scene node.
use super::markup::num;
use super::{Bounds, Image, Node, Writer};
use crate::error::{ApiError, Result};
use std::fmt::Write;

impl Writer<'_> {
    pub(super) fn image(&mut self, out: &mut String, node: &Node, opacity: f64) -> Result<()> {
        let image = node
            .asset_id
            .as_ref()
            .and_then(|id| self.images.get(id))
            .ok_or_else(|| ApiError::new("RESOURCE_NOT_READY", "Image asset is not loaded"))?;
        // The image viewport already clips to the bounds; a radius needs a rounded clip.
        let clip = node
            .radius
            .each()
            .iter()
            .any(|r| *r > 0.0)
            .then(|| self.clip_path(out, node.bounds, node.radius));
        out.push_str("<g");
        if let Some(clip) = clip {
            let _ = write!(out, " clip-path=\"url(#{clip})\"");
        }
        if opacity < 1.0 {
            let _ = write!(out, " opacity=\"{}\"", num(opacity));
        }
        out.push('>');
        out.push_str(&placed(image, node.bounds, &node.fit, node.crop));
        out.push_str("</g>");
        Ok(())
    }
}

/// `image`, or the part of it that `crop` selects (normalized), fitted into `b`, which cuts it.
pub(super) fn placed(image: &Image, b: Bounds, fit: &str, crop: Option<Bounds>) -> String {
    let fit = match fit {
        "cover" => "xMidYMid slice",
        "fit" | "fill" => "none",
        _ => "xMidYMid meet",
    };
    let place = format!(
        "x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"{fit}\"",
        num(b.x),
        num(b.y),
        num(b.width),
        num(b.height)
    );
    let href = image.data_uri();
    let Some(c) = crop else {
        return format!("<image {place} href=\"{href}\"/>");
    };
    let (w, h) = (f64::from(image.width), f64::from(image.height));
    format!(
        "<svg {place} viewBox=\"{} {} {} {}\"><image width=\"{}\" height=\"{}\" href=\"{href}\"/></svg>",
        num(c.x * w),
        num(c.y * h),
        num(c.width * w),
        num(c.height * h),
        num(w),
        num(h)
    )
}
