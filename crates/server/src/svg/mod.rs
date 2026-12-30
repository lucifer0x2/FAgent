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
mod made;
#[cfg(test)]
mod made_tests;
mod markup;
mod mask;
#[cfg(test)]
mod mask_tests;
mod names;
#[cfg(test)]
mod names_tests;
mod outline;
#[cfg(test)]
mod outline_tests;
mod paint;
mod shadow;
mod stops;
#[cfg(test)]
mod tests;
mod text;
#[cfg(test)]
mod text_tests;
mod turn;
#[cfg(test)]
mod turn_tests;
mod vector;
#[cfg(test)]
mod vector_tests;
use crate::{
    error::{ApiError, Result},
    jobs::check_export_bytes as check_budget,
};
use blend::Blends;
use fagent_layout::{
    Adjust, BlendMode, Effect, Fill, Flip, MaskKind, Paint, Repeat, SceneDecoration, SceneVector,
    Tags, TextPath, TextStroke,
};
use geometry::{shape, Radius};
pub use image_meta::Image;
use markup::{attr, num};
pub(crate) use outline::Tapers;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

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
    #[serde(default)]
    rotate: f64,
    #[serde(default)]
    flip: Flip,
    repeat: Option<Repeat>,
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
    text_path: Option<TextPath>,
}

impl Node {
    /// Whether it has a layer effect that is a `<filter>`.
    fn has_filter(&self) -> bool {
        let of = |effect: &Effect| matches!(effect, Effect::Blur { .. } | Effect::Texture { .. });
        self.effects
            .iter()
            .any(|effect| effect.shows() && of(effect))
    }

    /// How far its filters may bring something, px.
    fn reach(&self) -> f64 {
        let of = |effect: &Effect| match effect {
            Effect::Blur { radius } => 3.0 * f64::from(*radius),
            Effect::Texture { radius, .. } => (*radius).into(),
            _ => 0.0,
        };
        self.effects.iter().map(of).sum()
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
    let reach = nodes.iter().map(Node::reach).fold(0.0, f64::max);
    let mut writer = Writer {
        fonts: fonts.iter().map(|f| (f.id.as_str(), f)).collect(),
        children,
        images,
        id_attribute,
        clips: 0,
        numbered: nodes.iter().all(Node::has_numbers),
        names: HashSet::new(),
        tiles: HashMap::new(),
        defs: String::new(),
        blends,
        open: Vec::new(),
        by_id: nodes.iter().map(|n| (n.id.as_str(), n)).collect(),
        repeated: Vec::new(),
        picture,
        unit,
        reach: reach * unit,
        tapers: Tapers::default(),
        has_text: false,
        depth: nodes.len(),
    };
    let start = out.len();
    writer.node(&mut out, root, 0)?;
    out.insert_str(start, &writer.defs);
    out.push_str("</svg>");
    Ok(Svg {
        markup: out,
        has_text: writer.has_text,
    })
}

struct Writer<'a> {
    fonts: HashMap<&'a str, &'a Font>,
    by_id: HashMap<&'a str, &'a Node>,
    children: HashMap<&'a str, Vec<&'a Node>>,
    images: &'a HashMap<String, Image>,
    id_attribute: bool,
    clips: usize,
    /// Whether its elements have numbers for IDs, see [`names`].
    numbered: bool,
    /// The other IDs that the file has.
    names: HashSet<String>,
    /// The IDs of the tiles that `defs` has, by the node that is repeated.
    tiles: HashMap<&'a str, String>,
    /// What the file begins with: tiles and the patterns made of them, each after those that are in it.
    defs: String,
    blends: Blends<'a>,
    /// The IDs of the clips around what is written that have to be in each part of it.
    open: Vec<String>,
    /// The nodes that patterns repeat and that are being written, the outermost first: a tile is without
    /// the opacity of its node.
    repeated: Vec<&'a str>,
    /// What the file shows.
    picture: Bounds,
    /// Units of the file for one px.
    unit: f64,
    /// How far from what it shows something may be and still be seen, for its filters.
    reach: f64,
    tapers: Tapers,
    has_text: bool,
    depth: usize,
}

impl<'a> Writer<'a> {
    fn node(&mut self, out: &mut String, node: &'a Node, depth: usize) -> Result<()> {
        if depth > self.depth {
            return Err(ApiError::new("SCENE_INVALID", "Scene cycle"));
        }
        // A hidden node (`visible:false`) and its subtree write nothing, as they paint nothing.
        if node.hidden {
            return Ok(());
        }
        let children = self.children.get(node.id.as_str()).cloned();
        // CSS group opacity, as the renderer composites it: a node with children, several fills or
        // what casts a shadow, or text whose own elements overlap, wraps them in one `<g opacity>`; any other leaf carries
        // its opacity on its own elements.
        // An image is over its fills, and with the lowest one it counts as one, as in the renderer.
        let lowest = node.kind == "image" || node.fill != "transparent";
        let fills = usize::from(lowest) + node.extra_fills.len();
        let tile = self.repeated.last() == Some(&node.id.as_str());
        let own = if tile { 1.0 } else { node.opacity };
        // Alone in the file a vector has its own units.
        let at = match depth == 0 && node.vector.is_some() {
            true => self.picture,
            false => node.bounds,
        };
        let group = node.has_filter()
            || node.mask.is_some()
            || own < 1.0
                && (children.as_ref().is_some_and(|c| !c.is_empty())
                    || fills > 1
                    || node.repeat.is_some()
                    || self.blends.holds(node)
                    || node.vector.as_ref().is_some_and(|v| !v.shadow.is_empty())
                    || text::self_overlaps(node));
        let opacity = if group { 1.0 } else { own };
        if self.id_attribute {
            let _ = write!(out, "<g id=\"{}\">", attr(&node.id));
        }
        // Blending ends at the root, which has nothing behind it, and so does that of a tile; neither
        // has a mask.
        let mode = match depth == 0 || tile || node.masks().is_some() {
            true => BlendMode::Normal,
            false => node.blend_mode,
        };
        if group || node.is_placed() || !mode.is_normal() {
            // One part, whatever is in it.
            let around = std::mem::take(&mut self.open);
            let mut content = String::new();
            self.in_place(&mut content, node, tile, |writer, content| match group {
                true => writer.group(content, node, children, (own, at), depth),
                false => writer.contents(content, node, children, opacity, depth),
            })?;
            self.open = around;
            self.part(out, mode, &content);
        } else {
            self.contents(out, node, children, opacity, depth)?;
        }
        if self.id_attribute {
            out.push_str("</g>");
        }
        // As soon as it is too large, however much is still to come.
        check_budget(out.len() + self.defs.len())
    }

    /// `node` with its `children` as one `<g>` with its filter, its mask and its `opacity`. `at` is its box in the
    /// units of the file.
    fn group(
        &mut self,
        content: &mut String,
        node: &'a Node,
        children: Option<Vec<&'a Node>>,
        (opacity, at): (f64, Bounds),
        depth: usize,
    ) -> Result<()> {
        let filter = self.filter(content, node, at);
        let mask = self.paint_mask(content, node, depth)?;
        // A mask is in the user space of what is around the group.
        let moved = matches!(filter, Some((_, Some(_))));
        let apart = mask.as_ref().filter(|_| moved);
        if let Some(id) = apart {
            let _ = write!(content, "<g mask=\"url(#{id})\">");
        }
        content.push_str("<g");
        if let Some((_, Some([x, y]))) = &filter {
            let _ = write!(content, " transform=\"translate({} {})\"", num(*x), num(*y));
        }
        if let Some((id, _)) = &filter {
            let _ = write!(content, " filter=\"url(#{id})\"");
        }
        // A browser applies it after the filter, whatever the order of the attributes is.
        if let Some(id) = mask.as_ref().filter(|_| !moved) {
            let _ = write!(content, " mask=\"url(#{id})\"");
        }
        if opacity < 1.0 {
            let _ = write!(content, " opacity=\"{}\"", num(opacity));
        }
        content.push('>');
        if let Some((_, Some([x, y]))) = &filter {
            let _ = write!(
                content,
                "<g transform=\"translate({} {})\">",
                num(-x),
                num(-y)
            );
        }
        self.contents(content, node, children, 1.0, depth)?;
        content.push_str(if moved { "</g></g>" } else { "</g>" });
        if apart.is_some() {
            content.push_str("</g>");
        }
        Ok(())
    }

    /// What `node` paints itself, then its `children`, in every place that it is in.
    fn contents(
        &mut self,
        out: &mut String,
        node: &'a Node,
        children: Option<Vec<&'a Node>>,
        opacity: f64,
        depth: usize,
    ) -> Result<()> {
        self.in_places(out, node, |writer, out| {
            writer.once(out, node, children, opacity, depth)
        })
    }

    fn once(
        &mut self,
        out: &mut String,
        node: &'a Node,
        children: Option<Vec<&'a Node>>,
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

    /// Writes a `<clipPath>` with the outline of a box and returns its ID, prefixed apart from node IDs.
    fn clip_path(&mut self, out: &mut String, bounds: Bounds, radius: Radius) -> String {
        self.define(
            out,
            "clip",
            "clipPath",
            &format!(">{}", shape(bounds, radius, None)),
        )
    }
}
