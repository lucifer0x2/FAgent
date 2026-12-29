//! Masks in SVG: a `<mask>` with a box of its paint for `mask`, and one with the node itself for
//! `isMask`, around a `<g>` of the siblings after it. Both say what of them counts, which Figma's own
//! files do in the same way.
use super::{geometry::shape, markup::num, vector, Bounds, Node, Radius, Writer};
use crate::error::Result;
use fagent_layout::MaskKind;
use std::fmt::Write;

impl Writer<'_> {
    /// Writes the `<mask>` for the paint of `node`, if it has one, and returns its ID.
    pub(super) fn paint_mask(
        &mut self,
        out: &mut String,
        node: &Node,
        depth: usize,
    ) -> Result<Option<String>> {
        let Some(paint) = &node.mask else {
            return Ok(None);
        };
        // The paint of a vector that is the whole file is placed in the units of its view box.
        let alone = node.vector.as_ref().filter(|_| depth == 0);
        let units = alone.and_then(|vector| vector::units(vector, node.bounds));
        let place = if units.is_some() {
            self.picture
        } else {
            node.bounds
        };
        let mut content = String::new();
        if let Some(fill) = self.fill(
            &mut content,
            paint,
            node.bounds,
            node.bounds,
            units.as_deref(),
        )? {
            content.push_str(&shape(place, Radius::default(), Some((&fill, 1.0))));
        }
        Ok(Some(self.mask(out, MaskKind::Alpha, &content)))
    }

    /// `children`, some of which mask those after them.
    pub(super) fn masked_children(
        &mut self,
        out: &mut String,
        children: &[&Node],
        depth: usize,
    ) -> Result<()> {
        // Each run begins with its mask, but for what is before the first.
        for run in children.chunk_by(|_, next| next.masks().is_none()) {
            let [first, rest @ ..] = run else { continue };
            let Some(kind) = first.masks() else {
                self.children(out, run, depth)?;
                continue;
            };
            let around = std::mem::take(&mut self.open);
            let (mut by, mut masked, mut content) = (String::new(), String::new(), String::new());
            self.children(&mut masked, rest, depth)?;
            if !masked.is_empty() {
                self.node(&mut by, first, depth)?;
                let id = self.mask(&mut content, kind, &by);
                let _ = write!(content, "<g mask=\"url(#{id})\">{masked}</g>");
            }
            self.open = around;
            self.part(out, Default::default(), &content);
        }
        Ok(())
    }

    fn mask(&mut self, out: &mut String, kind: MaskKind, content: &str) -> String {
        let id = self.id("mask");
        let kind = match kind {
            MaskKind::Alpha => "alpha",
            MaskKind::Luminance => "luminance",
        };
        // All that can be seen, and what a blur around the mask may bring into sight.
        let (
            Bounds {
                x,
                y,
                width,
                height,
            },
            reach,
        ) = (self.picture, self.reach);
        let [x, y] = [x, y].map(|v| num(v - reach));
        let [width, height] = [width, height].map(|v| num(v + 2.0 * reach));
        let _ = write!(
            out,
            "<mask id=\"{id}\" style=\"mask-type:{kind}\" maskUnits=\"userSpaceOnUse\" x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\">{content}</mask>"
        );
        id
    }
}
