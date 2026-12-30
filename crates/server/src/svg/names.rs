//! The IDs of what a file refers to. Several files may be in one page, where the first element with an ID is
//! the one that is meant, so an ID is made of what is in the element: the same export has the same, and
//! what a file needs twice is there once. Files with nothing but the fills, corners and clips that there
//! have always been keep the numbers they had.
use super::{Node, Writer};
use fagent_layout::{Paint, VectorFill};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fmt::Write;

impl Node {
    /// Whether all that it needs elements with IDs for is its clip, its corners and a simple gradient.
    pub(super) fn has_numbers(&self) -> bool {
        let plain = |paint: &Paint| paint.is_plain();
        let fill = Paint::deserialize(&self.fill);
        let fill = fill.is_ok_and(|fill| match self.kind.as_str() {
            "text" => matches!(fill, Paint::Solid(_)),
            _ => plain(&fill),
        });
        let vector = self.vector.as_ref().is_none_or(|vector| {
            let part = |part: fagent_layout::PaintedPart<'_>| {
                let filled = match part.fill {
                    Some(VectorFill::Paint(paint)) => plain(paint),
                    _ => true,
                };
                let stroke = part.stroke.map(|stroke| stroke.color);
                filled && stroke.is_none_or(|color| matches!(color, Paint::Solid(_)))
            };
            let looks = vector.extra_fills.is_empty() && vector.shadow.is_empty();
            looks && !vector.is_joined() && vector.paints().all(part)
        });
        let looks = self.extra_fills.is_empty() && self.effects.is_empty() && self.mask.is_none();
        let place = self.is_mask.is_none() && !self.is_placed() && self.blend_mode.is_normal();
        fill && vector
            && looks
            && place
            && self.adjust.is_none()
            && self.text_stroke.is_none()
            && self.text_path.is_none()
    }
}

impl Writer<'_> {
    /// The ID of an element of `kind` with this `content`, and whether the file does not have it yet.
    pub(super) fn name(&mut self, kind: &str, content: &str) -> (String, bool) {
        if self.numbered {
            self.clips += 1;
            return (format!("oc-{kind}-{}", self.clips), true);
        }
        let digest = Sha256::digest(content);
        let start = format!("oc-{kind}-");
        let id = digest[..8]
            .iter()
            .fold(start, |id, byte| format!("{id}{byte:02x}"));
        let is_new = self.names.insert(id.clone());
        (id, is_new)
    }

    /// Writes the element `tag` unless the file has it, and returns its ID. `rest` is what follows that: other
    /// attributes, `>` and the content.
    pub(super) fn define(&mut self, out: &mut String, kind: &str, tag: &str, rest: &str) -> String {
        let (id, is_new) = self.name(kind, &format!("{tag}{rest}"));
        if is_new {
            let _ = write!(out, "<{tag} id=\"{id}\"{rest}</{tag}>");
        }
        id
    }

    /// [`Writer::define`] for a paint, as the value of `fill`.
    pub(super) fn define_paint(
        &mut self,
        out: &mut String,
        kind: &str,
        tag: &str,
        rest: &str,
    ) -> String {
        let mut own = String::new();
        let id = self.define(&mut own, kind, tag, rest);
        if !own.is_empty() {
            let _ = write!(out, "<defs>{own}</defs>");
        }
        format!("url(#{id})")
    }
}
