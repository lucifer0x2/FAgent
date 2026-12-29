//! The shadows of a vector as one `<filter>` on a black copy of all it paints.
use super::{
    markup::{apart, attr, exact},
    Writer,
};
use fagent_layout::Shadow;
use std::fmt::Write;

impl Writer<'_> {
    /// Writes a `<filter>` that turns what goes through it into `shadows`, the first on top, and
    /// returns its ID. It holds all that can show in the picture.
    pub(super) fn shadow_filter(&mut self, out: &mut String, shadows: &[Shadow]) -> String {
        let id = self.id("shadow");
        let px = |length: f32| f64::from(length) * self.unit;
        let reach = shadows.iter().map(|s| {
            // 3 deviations, each half of the blur.
            px(s.x.abs().max(s.y.abs())) + 1.5 * px(s.blur) + self.unit
        });
        let reach = reach.fold(0.0, f64::max);
        let b = self.picture;
        let _ = write!(
            out,
            "<filter id=\"{id}\" filterUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" color-interpolation-filters=\"sRGB\">",
            exact(b.x - reach),
            exact(b.y - reach),
            exact(b.width + 2.0 * reach),
            exact(b.height + 2.0 * reach),
        );
        for (i, s) in shadows.iter().enumerate() {
            let shape = match s.blur > 0.0 {
                true => {
                    let deviation = exact(px(s.blur) / 2.0);
                    let _ = write!(
                        out,
                        "<feGaussianBlur in=\"SourceAlpha\" stdDeviation=\"{deviation}\" result=\"b{i}\"/>"
                    );
                    format!("b{i}")
                }
                false => "SourceAlpha".into(),
            };
            let (color, alpha) = apart(&s.color);
            let _ = write!(
                out,
                "<feOffset in=\"{shape}\" dx=\"{}\" dy=\"{}\" result=\"o{i}\"/><feFlood flood-color=\"{}\" flood-opacity=\"{}\"/><feComposite in2=\"o{i}\" operator=\"in\" result=\"s{i}\"/>",
                exact(px(s.x)),
                exact(px(s.y)),
                attr(&color),
                exact(alpha)
            );
        }
        out.push_str("<feMerge>");
        for i in (0..shadows.len()).rev() {
            let _ = write!(out, "<feMergeNode in=\"s{i}\"/>");
        }
        out.push_str("</feMerge></filter>");
        id
    }
}
