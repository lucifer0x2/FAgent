//! Text and image elements of one scene node.
use super::markup::num;
use super::{Bounds, Image, Node, Writer};
use crate::error::{ApiError, Result};
use fagent_layout::Adjust;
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
        let filter = self.adjust_filter(out, node.adjust.as_ref());
        out.push_str(&placed(image, node.bounds, &node.fit, node.crop, &filter));
        out.push_str("</g>");
        Ok(())
    }

    /// Writes the `<filter>` for what is done to the pixels of an image, and returns the attribute that
    /// refers to it; nothing for one that stays as it is.
    pub(super) fn adjust_filter(&mut self, out: &mut String, adjust: Option<&Adjust>) -> String {
        let Some(curves) = adjust.map(Adjust::curves) else {
            return String::new();
        };
        let id = self.id("adjust");
        // Browsers cut off what a table gives after 8 bits, the painters round it.
        const HALF: f64 = 0.5 / 255.0;
        let list = |values: &[f32], more: f64| {
            let values = values.iter().map(|v| fine(f64::from(*v) + more));
            values.collect::<Vec<_>>().join(" ")
        };
        let _ = write!(
            out,
            "<filter id=\"{id}\" x=\"0\" y=\"0\" width=\"1\" height=\"1\" color-interpolation-filters=\"sRGB\"><feComponentTransfer>"
        );
        for (channel, curve) in ["R", "G", "B"].iter().zip(&curves.channels) {
            let _ = write!(
                out,
                "<feFunc{channel} type=\"table\" tableValues=\"{}\"/>",
                list(curve, HALF)
            );
        }
        let rows = curves
            .matrix
            .map(|[r, g, b]| list(&[r, g, b, 0.0, 0.0], 0.0));
        let _ = write!(
            out,
            "</feComponentTransfer><feColorMatrix type=\"matrix\" values=\"{} 0 0 0 1 0\"/></filter>",
            rows.join(" ")
        );
        format!(" filter=\"url(#{id})\"")
    }
}

/// With five digits after the point: [`num`] has less than a step of 255 in a sum of three.
fn fine(value: f64) -> String {
    let fixed = format!("{value:.5}");
    let trimmed = fixed.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        "0".into()
    } else {
        trimmed.into()
    }
}

/// `image`, or the part of it that `crop` selects (normalized), fitted into `b`, which cuts it. `filter` is
/// an attribute of [`Writer::adjust_filter`].
pub(super) fn placed(
    image: &Image,
    b: Bounds,
    fit: &str,
    crop: Option<Bounds>,
    filter: &str,
) -> String {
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
        return format!("<image {place}{filter} href=\"{href}\"/>");
    };
    let (w, h) = (f64::from(image.width), f64::from(image.height));
    format!(
        "<svg {place} viewBox=\"{} {} {} {}\"><image width=\"{}\" height=\"{}\"{filter} href=\"{href}\"/></svg>",
        num(c.x * w),
        num(c.y * h),
        num(c.width * w),
        num(c.height * h),
        num(w),
        num(h)
    )
}
