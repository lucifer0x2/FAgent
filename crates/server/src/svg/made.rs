//! Paints and effects that are pictures to Vello. A pattern is the elements of the node it repeats; noise
//! and a mesh embed the picture that Vello draws; a texture is a filter with the same noise. Effects on
//! whole pixels have no element: `jobs/undrawn.rs` says so.
use super::{elements::placed, geometry::Radius, markup::num, Bounds, Image, Node, Writer};
use crate::error::{ApiError, Result};
use fagent_layout::{Effect, MadePaint, PatternOffset};
use fagent_paint_vello::export::{frequency, picture, OCTAVES};
use std::fmt::Write;

/// How a node is repeated.
struct Tiles {
    scale: f64,
    gap: f64,
    offset: Option<PatternOffset>,
    opacity: f64,
}

impl<'a> Writer<'a> {
    /// See [`Writer::fill`]. `None` for a pattern of a node that is hidden, is not in the file or needs
    /// the pattern itself.
    pub(super) fn made_fill(
        &mut self,
        out: &mut String,
        paint: &MadePaint,
        b: Bounds,
        area: Bounds,
        units: Option<&str>,
    ) -> Result<Option<String>> {
        if let MadePaint::Pattern {
            node_id,
            scale,
            gap,
            offset,
            opacity,
        } = paint
        {
            let place = Tiles {
                scale: (*scale).into(),
                gap: (*gap).into(),
                offset: *offset,
                opacity: (*opacity).into(),
            };
            return self.tiles(node_id, place, b, units);
        }
        let failed = || ApiError::new("WORKER_FAILED", "A paint has no picture");
        let made = picture(paint).ok_or_else(failed)?;
        let image = Image::new("image/png", made.png).ok_or_else(failed)?;
        let [_, _, width, height] = made.area;
        // Of noise its tile, of a mesh all of the box.
        let (cell, content) = match paint {
            MadePaint::Mesh { .. } => (area, placed(&image, b, "fit", None, "")),
            _ => {
                let tile = Bounds { width, height, ..b };
                (tile, placed(&image, tile, "fit", None, ""))
            }
        };
        Ok(Some(self.pattern(out, cell, units, &content)))
    }

    fn tiles(
        &mut self,
        id: &str,
        place: Tiles,
        b: Bounds,
        units: Option<&str>,
    ) -> Result<Option<String>> {
        let Some(node) = self.by_id.get(id).copied() else {
            return Ok(None);
        };
        let of = node.bounds;
        let empty = node.hidden || of.width <= 0.0 || of.height <= 0.0;
        if empty || self.repeated.iter().any(|open| *open == node.id) {
            return Ok(None);
        }
        let tile = match self.tiles.get(id) {
            Some(tile) => tile.clone(),
            None => self.tile(node)?,
        };

        let Tiles {
            scale,
            gap,
            offset,
            opacity,
        } = place;
        let (width, height) = (of.width * scale + gap, of.height * scale + gap);
        let (columns, rows, places): (f64, f64, &[[f64; 2]]) = match offset {
            None => (1.0, 1.0, &[[0.0, 0.0]]),
            Some(PatternOffset::Row) => (1.0, 2.0, &[[0.0, 0.0], [0.5, 1.0], [-0.5, 1.0]]),
            Some(PatternOffset::Column) => (2.0, 1.0, &[[0.0, 0.0], [1.0, 0.5], [1.0, -0.5]]),
        };
        let mut cell = String::new();
        if opacity < 1.0 {
            let _ = write!(cell, "<g opacity=\"{}\">", num(opacity));
        }
        for [column, row] in places {
            let _ = write!(
                cell,
                "<use href=\"#{tile}\" transform=\"translate({} {}) scale({}) translate({} {})\"/>",
                num(b.x + column * width),
                num(b.y + row * height),
                num(scale),
                num(-of.x),
                num(-of.y)
            );
        }
        if opacity < 1.0 {
            cell.push_str("</g>");
        }
        let bounds = Bounds {
            width: width * columns,
            height: height * rows,
            ..b
        };
        // Not where it is used: a `<use>` of a tile would have a copy of every pattern in it, and those of
        // the ones in them.
        let mut defs = std::mem::take(&mut self.defs);
        let fill = self.pattern(&mut defs, bounds, units, &cell);
        self.defs = defs;
        Ok(Some(fill))
    }

    /// Writes `node` for the patterns that repeat it, once for all of them, and returns the ID.
    fn tile(&mut self, node: &'a Node) -> Result<String> {
        let of = node.bounds;
        // What its filters may show is its box, wherever that is.
        let (picture, unit) = (self.picture, self.unit);
        (self.picture, self.unit) = (of, 1.0);
        let ids = std::mem::replace(&mut self.id_attribute, false);
        let open = std::mem::take(&mut self.open);
        self.repeated.push(&node.id);
        let mut content = String::new();
        // Not at 0, where a vector would have the units of the file.
        let written = self.node(&mut content, node, 1);
        self.repeated.pop();
        (self.id_attribute, self.open) = (ids, open);
        (self.picture, self.unit) = (picture, unit);
        written?;

        let mut defs = std::mem::take(&mut self.defs);
        defs.push_str("<defs>");
        let clip = self.clip_path(&mut defs, of, Radius::default());
        let rest = format!(" clip-path=\"url(#{clip})\">{content}");
        let id = self.define(&mut defs, "tile", "g", &rest);
        defs.push_str("</defs>");
        self.defs = defs;
        self.tiles.insert(&node.id, id.clone());
        Ok(id)
    }

    /// Writes the `<filter>` of the layer effects of `node` that SVG has, one after the other. It holds
    /// everything that can show in the picture, and what is close enough to get into it. Returns its ID,
    /// and where the user space has to begin that it is used in, if that is not the one of the file: at
    /// the corner of `b`, the box of the node, as the noise does.
    pub(super) fn filter(
        &mut self,
        out: &mut String,
        node: &Node,
        b: Bounds,
    ) -> Option<(String, Option<[f64; 2]>)> {
        let (mut steps, mut reach, mut corner) = (String::new(), 0.0, None);
        for (i, effect) in node.effects.iter().enumerate() {
            match effect {
                Effect::Blur { radius } if *radius > 0.0 => {
                    let radius = f64::from(*radius) * self.unit;
                    let _ = write!(steps, "<feGaussianBlur stdDeviation=\"{}\"/>", num(radius));
                    reach += 3.0 * radius + self.unit;
                }
                Effect::Texture { size, radius } if *radius > 0.0 => {
                    let frequency = frequency(f64::from(*size)) / self.unit;
                    let radius = f64::from(*radius) * self.unit;
                    let before = match steps.is_empty() {
                        true => "SourceGraphic".to_owned(),
                        false => {
                            // Name the result of the last step: the noise comes in between.
                            let end = steps.len() - "/>".len();
                            steps.insert_str(end, &format!(" result=\"s{i}\""));
                            format!("s{i}")
                        }
                    };
                    let _ = write!(
                        steps,
                        "<feTurbulence type=\"fractalNoise\" baseFrequency=\"{frequency}\" numOctaves=\"{OCTAVES}\" result=\"n{i}\"/><feDisplacementMap in=\"{before}\" in2=\"n{i}\" scale=\"{}\" xChannelSelector=\"R\" yChannelSelector=\"G\"/>",
                        num(2.0 * radius)
                    );
                    reach += radius + self.unit;
                    corner = Some([b.x, b.y]);
                }
                _ => {}
            }
        }
        if steps.is_empty() {
            return None;
        }
        let picture = self.picture;
        let [x, y] = corner.unwrap_or_default();
        let rest = format!(
            " filterUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" color-interpolation-filters=\"sRGB\">{steps}",
            num(picture.x - x - reach),
            num(picture.y - y - reach),
            num(picture.width + 2.0 * reach),
            num(picture.height + 2.0 * reach)
        );
        Some((self.define(out, "blur", "filter", &rest), corner))
    }
}
