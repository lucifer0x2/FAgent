//! SVG markup of a computed scene, without a browser. It follows the renderer's paint rules
//! (`renderer/paint.ts`): scene order, fill then text or image, clip by every clipping ancestor,
//! and CSS group opacity (`renderer/layers.ts`). Text keeps the scene's measured lines and is not
//! outlined; images embed their original bytes; vectors keep their path data.
mod blend;
#[cfg(test)]
mod blend_tests;
mod decoration;
mod elements;
mod geometry;
mod image_meta;
mod markup;
mod mask;
#[cfg(test)]
mod mask_tests;
mod paint;
mod stops;
#[cfg(test)]
mod tests;
mod text;
#[cfg(test)]
mod text_tests;
mod vector;
#[cfg(test)]
mod vector_tests;
use crate::error::{ApiError, Result};
use blend::Blends;
use fagent_layout::{
    Adjust, BlendMode, Effect, Fill, MaskKind, Paint, SceneDecoration, SceneVector, Tags,
    TextStroke,
};
use geometry::{shape, Radius};
pub use image_meta::Image;
use markup::{attr, num};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashMap, fmt::Write};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    id: String,
    parent_id: Option<String>,
    kind: String,
    bounds: Bounds,
    #[serde(default)]
    lines: Vec<Line>,
    font_id: Option<String>,
    #[serde(default)]
    font_size: f64,
    #[serde(default)]
    letter_spacing: f64,
    decoration: Option<SceneDecoration>,
    #[serde(default)]
    font_features: Tags<u16>,
    #[serde(default)]
    font_variations: Tags<f32>,
    #[serde(default)]
    fill: Value,
    #[serde(default)]
    extra_fills: Vec<Fill>,
    #[serde(default)]
    effects: Vec<Effect>,
    #[serde(default)]
    blend_mode: BlendMode,
    mask: Option<Paint>,
    is_mask: Option<MaskKind>,
    asset_id: Option<String>,
    #[serde(default)]
    fit: String,
    adjust: Option<Adjust>,
    #[serde(default = "one")]
    opacity: f64,
    #[serde(default)]
    clip: bool,
    #[serde(flatten)]
    radius: Radius,
    crop: Option<Bounds>,
    #[serde(default)]
    hidden: bool,
    vector: Option<SceneVector>,
    text_stroke: Option<TextStroke>,
}

impl Node {
    /// The deviation of its layer blur.
    fn blur(&self) -> Option<f64> {
        self.effects.iter().find_map(|effect| match effect {
            Effect::Blur { radius } if *radius > 0.0 => Some(f64::from(*radius)),
            _ => None,
        })
    }

    /// How it masks the siblings after it, when it does.
    fn masks(&self) -> Option<MaskKind> {
        self.is_mask.filter(|_| !self.hidden)
    }
}

#[derive(Deserialize, Clone, Copy)]
struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Deserialize)]
struct Line {
    text: String,
    x: f64,
    y: f64,
    #[serde(default)]
    width: f64,
    #[serde(rename = "inkBounds")]
    ink_bounds: Option<Bounds>,
    #[serde(default)]
    gaps: Vec<[f32; 2]>,
}

#[derive(Deserialize)]
struct Font {
    id: String,
    family: String,
    weight: Value,
    style: String,
}

fn invalid(_: serde_json::Error) -> ApiError {
    ApiError::new("SCENE_INVALID", "Scene cannot be converted to SVG")
}

fn one() -> f64 {
    1.0
}

/// The markup and whether it holds text. Production export embeds validated font faces.
pub struct Svg {
    pub markup: String,
    pub has_text: bool,
}

/// `images` holds every image asset the scene paints, by asset ID. With `id_attribute`, each
/// node's elements sit in a `<g id="<nodeId>">`.
pub fn scene_to_svg(
    scene: &Value,
    images: &HashMap<String, Image>,
    id_attribute: bool,
) -> Result<Svg> {
    let nodes: Vec<Node> = serde_json::from_value(scene["nodes"].clone()).map_err(invalid)?;
    let fonts: Vec<Font> = serde_json::from_value(scene["fonts"].clone()).unwrap_or_default();
    let root = nodes
        .iter()
        .find(|n| n.parent_id.is_none())
        .ok_or_else(|| ApiError::new("SCENE_INVALID", "Scene has no root node"))?;
    let mut children: HashMap<&str, Vec<&Node>> = HashMap::new();
    for node in &nodes {
        if let Some(parent) = &node.parent_id {
            children.entry(parent).or_default().push(node);
        }
    }
    let (w, h) = (num(root.bounds.width), num(root.bounds.height));
    let view_box = match &root.vector {
        Some(vector) => vector::view_box(vector),
        None => format!("0 0 {w} {h}"),
    };
    let blends = Blends::new(&nodes);
    // What is around the file has nothing to do with it.
    let alone = match blends.is_empty() {
        true => "",
        false => " style=\"isolation:isolate\"",
    };
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"{view_box}\"{alone}>"
    );
    // In the units of the file, which are those of the view box for a vector alone.
    let alone = root.vector.as_ref();
    let alone = alone.and_then(|vector| vector::in_its_units(vector, root.bounds));
    let (picture, unit) = alone.unwrap_or((root.bounds, 1.0));
    let blur = nodes.iter().filter_map(Node::blur).fold(0.0, f64::max);
    let mut writer = Writer {
        fonts: fonts.iter().map(|f| (f.id.as_str(), f)).collect(),
        children,
        images,
        id_attribute,
        clips: 0,
        blends,
        open: Vec::new(),
        picture,
        unit,
        reach: 3.0 * blur * unit,
        has_text: false,
        depth: nodes.len(),
    };
    writer.node(&mut out, root, 0)?;
    out.push_str("</svg>");
    Ok(Svg {
        markup: out,
        has_text: writer.has_text,
    })
}

struct Writer<'a> {
    fonts: HashMap<&'a str, &'a Font>,
    children: HashMap<&'a str, Vec<&'a Node>>,
    images: &'a HashMap<String, Image>,
    id_attribute: bool,
    clips: usize,
    blends: Blends<'a>,
    /// The IDs of the clips around what is written that have to be in each part of it.
    open: Vec<String>,
    /// What the file shows.
    picture: Bounds,
    /// Units of the file for one px.
    unit: f64,
    /// How far from what it shows something may be and still be seen, for a blur.
    reach: f64,
    has_text: bool,
    depth: usize,
}

impl Writer<'_> {
    fn node(&mut self, out: &mut String, node: &Node, depth: usize) -> Result<()> {
        if depth > self.depth {
            return Err(ApiError::new("SCENE_INVALID", "Scene cycle"));
        }
        // A hidden node (`visible:false`) and its subtree write nothing, as they paint nothing.
        if node.hidden {
            return Ok(());
        }
        let children = self.children.get(node.id.as_str()).cloned();
        // CSS group opacity, as the renderer composites it: a node with children or several fills, or
        // text whose own elements overlap, wraps them in one `<g opacity>`; any other leaf carries
        // its opacity on its own elements.
        let fills = usize::from(node.fill != "transparent") + node.extra_fills.len();
        let blur = node.blur();
        let group = blur.is_some()
            || node.mask.is_some()
            || node.opacity < 1.0
                && (children.as_ref().is_some_and(|c| !c.is_empty())
                    || fills > 1
                    || self.blends.holds(node)
                    || text::self_overlaps(node));
        let opacity = if group { 1.0 } else { node.opacity };
        if self.id_attribute {
            let _ = write!(out, "<g id=\"{}\">", attr(&node.id));
        }
        // Blending ends at the root, which has nothing behind it, and neither has a mask.
        let mode = match (depth, node.masks()) {
            (0, _) | (_, Some(_)) => BlendMode::Normal,
            _ => node.blend_mode,
        };
        if group || !mode.is_normal() {
            // One part, whatever is in it.
            let around = std::mem::take(&mut self.open);
            let mut content = String::new();
            let filter = blur.map(|radius| self.blur_filter(&mut content, radius));
            let mask = self.paint_mask(&mut content, node, depth)?;
            if group {
                content.push_str("<g");
                // In the order in which a browser applies them, whatever that of the attributes is.
                for (attribute, id) in [("filter", &filter), ("mask", &mask)] {
                    if let Some(id) = id {
                        let _ = write!(content, " {attribute}=\"url(#{id})\"");
                    }
                }
                if node.opacity < 1.0 {
                    let _ = write!(content, " opacity=\"{}\"", num(node.opacity));
                }
                content.push('>');
            }
            self.contents(&mut content, node, children, opacity, depth)?;
            if group {
                content.push_str("</g>");
            }
            self.open = around;
            self.part(out, mode, &content);
        } else {
            self.contents(out, node, children, opacity, depth)?;
        }
        if self.id_attribute {
            out.push_str("</g>");
        }
        Ok(())
    }

    /// What `node` paints itself, then its `children`.
    fn contents(
        &mut self,
        out: &mut String,
        node: &Node,
        children: Option<Vec<&Node>>,
        opacity: f64,
        depth: usize,
    ) -> Result<()> {
        let mut own = Vec::new();
        if node.kind != "text" {
            let bottom = Paint::deserialize(&node.fill).map_err(invalid)?;
            let bottom = (&bottom, BlendMode::Normal);
            for (fill, mode) in
                std::iter::once(bottom).chain(node.extra_fills.iter().map(Fill::as_ref))
            {
                let mut part = String::new();
                if !matches!(fill, Paint::Solid(color) if color == "transparent") {
                    self.paint(&mut part, node, fill, opacity)?;
                }
                own.push((mode, part));
            }
        }
        let mut content = String::new();
        match node.kind.as_str() {
            "text" => self.text(&mut content, node, opacity)?,
            "image" => self.image(&mut content, node, opacity)?,
            "vector" => own.extend(self.vector(node, opacity, depth == 0)?),
            _ => {}
        }
        own.push((BlendMode::Normal, content));
        self.parts(out, own);
        let Some(children) = children.filter(|c| !c.is_empty()) else {
            return Ok(());
        };
        if !node.clip {
            return self.masked_children(out, &children, depth + 1);
        }
        let clip = self.clip_path(out, node.bounds, node.radius);
        if self.blends.opens(node) {
            self.open.push(clip);
            self.masked_children(out, &children, depth + 1)?;
            self.open.pop();
            return Ok(());
        }
        let around = std::mem::take(&mut self.open);
        let mut content = format!("<g clip-path=\"url(#{clip})\">");
        self.masked_children(&mut content, &children, depth + 1)?;
        content.push_str("</g>");
        self.open = around;
        self.part(out, BlendMode::Normal, &content);
        Ok(())
    }

    /// Writes the `<filter>` of a layer blur and returns its ID. It holds everything that can show in
    /// the picture, and what is close enough to blur into it.
    fn blur_filter(&mut self, out: &mut String, radius: f64) -> String {
        self.clips += 1;
        let id = format!("oc-blur-{}", self.clips);
        let radius = radius * self.unit;
        let (b, reach) = (self.picture, 3.0 * radius + self.unit);
        let _ = write!(
            out,
            "<filter id=\"{id}\" filterUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" color-interpolation-filters=\"sRGB\"><feGaussianBlur stdDeviation=\"{}\"/></filter>",
            num(b.x - reach),
            num(b.y - reach),
            num(b.width + 2.0 * reach),
            num(b.height + 2.0 * reach),
            num(radius)
        );
        id
    }

    /// Writes a `<clipPath>` with the outline of a box and returns its ID, prefixed apart from node IDs.
    fn clip_path(&mut self, out: &mut String, bounds: Bounds, radius: Radius) -> String {
        self.clips += 1;
        let id = format!("oc-clip-{}", self.clips);
        let _ = write!(
            out,
            "<clipPath id=\"{id}\">{}</clipPath>",
            shape(bounds, radius, None)
        );
        id
    }
}
