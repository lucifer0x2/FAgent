//! `rotate`, `flip` and `repeat` in SVG: a `transform` on a `<g>` around all that is written of a node, in which
//! everything keeps the numbers of layout, and a `<use>` per copy.
use super::{markup::num, Bounds, Node, Writer};
use crate::error::Result;
use fagent_layout::{turned, Repeat};
use fagent_vector::kurbo::{Affine, Rect};
use std::fmt::Write;

impl Node {
    pub(super) fn is_turned(&self) -> bool {
        self.rotate != 0.0 || !self.flip.is_none()
    }

    /// Whether it is one thing for what is around it, and a group for what blends in it.
    pub(super) fn is_placed(&self) -> bool {
        self.is_turned() || self.repeat.is_some()
    }

    fn middle(&self) -> (f64, f64) {
        let b = self.bounds;
        (b.x + b.width / 2.0, b.y + b.height / 2.0)
    }

    /// From where it is written to where it is seen.
    fn turn(&self) -> Affine {
        let (middle, [x, y]) = (self.middle(), self.flip.scale());
        let turn = turned(self.rotate) * Affine::scale_non_uniform(x, y);
        Affine::translate(middle) * turn * Affine::translate((-middle.0, -middle.1))
    }

    /// The same as the attribute.
    fn transform(&self) -> String {
        let (x, y) = self.middle();
        let (angle, x, y) = (num(self.rotate), num(x), num(y));
        if self.flip.is_none() {
            return format!(" transform=\"rotate({angle} {x} {y})\"");
        }
        let [across, down] = self.flip.scale().map(num);
        let (back_x, back_y) = (num(-self.middle().0), num(-self.middle().1));
        let rotate = match self.rotate {
            0.0 => String::new(),
            _ => format!("rotate({angle}) "),
        };
        format!(" transform=\"translate({x} {y}) {rotate}scale({across} {down}) translate({back_x} {back_y})\"")
    }
}

/// The box around what is in `b` before each of `ways` brought it there.
fn before(b: Bounds, ways: impl Iterator<Item = Affine>) -> Bounds {
    let b = Rect::new(b.x, b.y, b.x + b.width, b.y + b.height);
    let all = ways.map(|way| way.inverse().transform_rect_bbox(b));
    let all = all.reduce(|a, b| a.union(b)).unwrap_or(b);
    Bounds {
        x: all.x0,
        y: all.y0,
        width: all.width(),
        height: all.height(),
    }
}

impl<'a> Writer<'a> {
    /// Has `write` write `node` where it is seen. What a pattern repeats is upright.
    pub(super) fn in_place(
        &mut self,
        out: &mut String,
        node: &'a Node,
        tile: bool,
        write: impl FnOnce(&mut Self, &mut String) -> Result<()>,
    ) -> Result<()> {
        let is_turned = node.is_turned() && !tile;
        let alone = node.is_placed() && self.blends.holds(node);
        if !is_turned && !alone {
            return write(self, out);
        }
        let transform = if is_turned {
            node.transform()
        } else {
            String::new()
        };
        let style = if alone {
            " style=\"isolation:isolate\""
        } else {
            ""
        };
        let _ = write!(out, "<g{transform}{style}>");
        let picture = self.picture;
        if is_turned {
            self.picture = before(picture, std::iter::once(node.turn()));
        }
        write(self, out)?;
        self.picture = picture;
        out.push_str("</g>");
        Ok(())
    }

    /// Has `write` write what `node` paints in one of its places, and refers to that in the others.
    pub(super) fn in_places(
        &mut self,
        out: &mut String,
        node: &'a Node,
        write: impl FnOnce(&mut Self, &mut String) -> Result<()>,
    ) -> Result<()> {
        let Some(repeat) = &node.repeat else {
            return write(self, out);
        };
        let b = node.bounds;
        let bounds = [b.x, b.y, b.width, b.height].map(|v| v as f32);
        let [x, y, width, height] = bounds;
        let bounds = fagent_layout::Bounds {
            x,
            y,
            width,
            height,
        };
        let picture = self.picture;
        self.picture = before(picture, repeat.places(&bounds).into_iter());
        let mut content = String::new();
        write(self, &mut content)?;
        let (id, is_new) = self.name("copy", &content);
        // The same may be painted twice, here it is no definition.
        let named = match is_new {
            true => format!(" id=\"{id}\""),
            false => String::new(),
        };
        let _ = write!(out, "<g{named}>{content}</g>");
        self.picture = picture;
        for k in 1..repeat.count() {
            let k = f64::from(k);
            let place = match repeat {
                Repeat::Linear { offset, .. } => {
                    let [x, y] = offset.map(|v| num(f64::from(v) * k));
                    format!("translate({x} {y})")
                }
                Repeat::Radial {
                    count,
                    center,
                    angle,
                } => {
                    let step = angle.map_or(360.0 / f64::from(*count), f64::from);
                    let [x, y] = center.map(f64::from);
                    let (x, y) = (b.x + b.width * x, b.y + b.height * y);
                    format!("rotate({} {} {})", num(step * k), num(x), num(y))
                }
            };
            let _ = write!(out, "<use href=\"#{id}\" transform=\"{place}\"/>");
        }
        Ok(())
    }
}
