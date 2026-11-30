//! scene-3 → Vello drawing calls, in the Canvas2D painter's order: outer shadows,
//! fill, text/image, inset shadows, children (clipped when `clip`), then stroke.
use crate::color;
use crate::geometry;
use crate::lod::{self, StandIn};
use crate::painter::Painter;
use crate::prepared::Cached;
pub use crate::prepared::Prepared;
use crate::resources::{Image, Resources};
use crate::shadow::{self, Shadows};
use crate::text_lod::{self, TextLod};
use crate::{cull, stroke};
use fagent_layout::{Asset, Font, SceneNode};
use serde::Deserialize;
use vello_common::kurbo::{Affine, BezPath, Rect};
use vello_common::paint::{self, PaintType};
use vello_common::peniko::{Color, Extend, ImageQuality, ImageSampler};

/// The parts of a scene-3 document the painter reads; other fields are ignored.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaintScene {
    #[serde(default)]
    pub provenance: Option<Provenance>,
    pub nodes: Vec<SceneNode>,
    #[serde(default)]
    pub fonts: Vec<Font>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// Only the viewport is read: raster size = ceil(viewport × scale).
#[derive(Clone, Debug, Deserialize)]
pub struct Provenance {
    pub viewport: Viewport,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Viewport {
    pub width: f64,
    pub height: f64,
}

impl PaintScene {
    /// Device size for `scale`, from the scene viewport.
    pub fn device_size(&self, scale: f64) -> Option<(u32, u32)> {
        let v = self.provenance.as_ref()?.viewport;
        let (w, h) = ((v.width * scale).ceil(), (v.height * scale).ceil());
        (w >= 1.0 && h >= 1.0 && w <= 65535.0 && h <= 65535.0).then_some((w as u32, h as u32))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EncodeOptions {
    pub shadows: Shadows,
    /// Device-px rect being drawn; subtrees whose extent misses it are skipped.
    /// `None` encodes everything.
    pub viewport: Option<Rect>,
    /// Level of detail: text whose font size is below this many device px is drawn as
    /// one translucent bar per line ("greeking"); 0 always draws glyphs.
    pub greek_below_px: f64,
    /// Level of detail: a subtree whose stand-in's longest side is below this many
    /// device px at `lod_scale` is drawn as its stand-in ([`crate::lod`]); 0 = off.
    pub collapse_below_px: f64,
    /// Device scale the collapse decision uses (the viewer passes its zoom band's
    /// scale, so decisions change only at band edges); 0 or less uses the camera's.
    pub lod_scale: f64,
    /// The stand-in color; [`StandIn::OwnFill`] only for comparison images.
    pub stand_in: StandIn,
    /// Level of detail: skip the clip layer of a node whose children all paint inside
    /// its clip shape. Not guaranteed byte-identical (antialiasing at touching edges,
    /// layer compositing rounding), so the viewer gates it like collapsing.
    pub elide_clips: bool,
    /// Viewer-only text level of detail (Task 53 prototypes); [`TextLod::OFF`] draws
    /// today's bars and outlines, and export always uses it.
    pub text: TextLod,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EncodeStats {
    /// Nodes and child groups the walk tested (hidden, culled, collapsed and drawn
    /// ones; [`crate::groups`]): the walk's cost.
    pub visited: usize,
    /// Of `visited`, the child groups tested.
    pub groups: usize,
    pub nodes: usize,
    pub glyphs: usize,
    /// Every layer pushed: node clips, group opacity, image clips, outer shadow cuts
    /// and blur filters, inset shadow clips and blurs, dash clips and per-side stroke
    /// wedge clips.
    pub layers: usize,
    /// Of `layers`, the isolated group-opacity layers.
    pub opacity_layers: usize,
    pub placeholders: usize,
    /// Subtrees and child groups skipped by viewport culling (counted at their root).
    pub culled: usize,
    /// Text lines drawn as bars by `greek_below_px`.
    pub greeked: usize,
    /// Subtrees and child groups drawn as their stand-in by `collapse_below_px` (counted
    /// at their root).
    pub collapsed: usize,
}

const MAX_DEPTH: usize = 128;

/// Placeholder colors: `#ffe4e6` behind a missing image, `#9f1239` / `#be123c` ink.
pub(crate) const PLACEHOLDER_BACKGROUND: Color = Color::from_rgba8(0xff, 0xe4, 0xe6, 0xff);
pub(crate) const MISSING_IMAGE_INK: Color = Color::from_rgba8(0x9f, 0x12, 0x39, 0xff);
pub(crate) const MISSING_FONT_INK: Color = Color::from_rgba8(0xbe, 0x12, 0x3c, 0xff);

/// Records `scene` into `p`; `camera` maps scene px to device px.
pub fn encode<P: Painter>(
    p: &mut P,
    scene: &PaintScene,
    resources: &mut Resources,
    camera: Affine,
    options: EncodeOptions,
) -> EncodeStats {
    encode_prepared(p, scene, &Prepared::new(scene), resources, camera, options)
}

/// [`encode`] with a [`Prepared`] built from this same, unchanged `scene` (see the
/// contract on [`Prepared`]: a different or edited node list is unsupported).
pub fn encode_prepared<P: Painter>(
    p: &mut P,
    scene: &PaintScene,
    prepared: &Prepared,
    resources: &mut Resources,
    camera: Affine,
    options: EncodeOptions,
) -> EncodeStats {
    encode_nodes(p, &scene.nodes, prepared, resources, camera, options)
}

/// [`encode_prepared`] for a node list and a [`Prepared::from_nodes`] of that exact,
/// unchanged list. Only a length mismatch is asserted, and only in debug builds.
pub fn encode_nodes<P: Painter>(
    p: &mut P,
    nodes: &[SceneNode],
    prepared: &Prepared,
    resources: &mut Resources,
    camera: Affine,
    options: EncodeOptions,
) -> EncodeStats {
    debug_assert_eq!(
        nodes.len(),
        prepared.len(),
        "Prepared built from another list"
    );
    let [a, b, c, d, _, _] = camera.as_coeffs();
    let device_scale = (a * d - b * c).abs().sqrt().max(1e-6);
    let mut options = options;
    if options.lod_scale.is_nan() || options.lod_scale <= 0.0 {
        options.lod_scale = device_scale;
    }
    let mut e = Encoder {
        nodes,
        prepared,
        resources,
        camera,
        options,
        device_scale,
        stats: EncodeStats::default(),
    };
    p.set_transform(camera);
    for &i in &prepared.roots {
        e.draw(p, i, 1.0, 0);
    }
    e.stats
}

struct Encoder<'a> {
    nodes: &'a [SceneNode],
    prepared: &'a Prepared,
    resources: &'a mut Resources,
    camera: Affine,
    options: EncodeOptions,
    device_scale: f64,
    stats: EncodeStats,
}

impl Encoder<'_> {
    fn draw<P: Painter>(&mut self, p: &mut P, i: usize, alpha: f32, depth: usize) {
        self.stats.visited += 1;
        // A hidden node (`visible:false`) and its subtree are never painted.
        if depth > MAX_DEPTH || self.nodes[i].hidden {
            return;
        }
        if let Some(view) = self.options.viewport {
            if !cull::visible(self.prepared.extents[i], self.camera, view) {
                self.stats.culled += 1;
                return;
            }
        }
        let nodes = self.nodes;
        let n = &nodes[i];
        let a = alpha * n.opacity;
        if a <= 0.0 {
            return;
        }
        // Level of detail: decided before any cache or path lookup for this node.
        let lod = &self.prepared.lod;
        let collapse = self.options.collapse_below_px;
        if collapse > 0.0 && f64::from(lod.longest(i)) * self.options.lod_scale < collapse {
            self.stats.collapsed += 1;
            let color = match self.options.stand_in {
                StandIn::Coverage => lod.color(i),
                StandIn::OwnFill => lod::own_fill(self.prepared, i, n),
            };
            lod.draw(p, i, color, alpha);
            return;
        }
        self.stats.nodes += 1;
        // One cache lookup per drawn node, shared by `overlaps` and `contents`.
        let lookup = self.prepared.cached(i, n);
        let c = lookup.get();
        // Group opacity needs an isolated layer only when parts can overlap.
        if a < 1.0 && self.overlaps(i, c.fill) {
            self.stats.layers += 1;
            self.stats.opacity_layers += 1;
            p.push_opacity_layer(a);
            self.contents(p, i, c, 1.0, depth);
            p.pop_layer();
        } else {
            self.contents(p, i, c, a, depth);
        }
    }

    /// Node `i`'s children in paint order: through its child groups when it has them.
    fn children<P: Painter>(&mut self, p: &mut P, i: usize, alpha: f32, depth: usize) {
        let prepared = self.prepared;
        let kids = &prepared.children[i];
        match prepared.groups.top(i, kids.len()) {
            Some(top) => self.groups(p, kids, top, alpha, depth),
            None => {
                for &k in kids {
                    self.draw(p, k, alpha, depth + 1);
                }
            }
        }
    }

    /// Child groups `range` of a node at `depth` whose children are `kids`: each is
    /// culled, collapsed or opened in order ([`crate::groups`]).
    fn groups<P: Painter>(
        &mut self,
        p: &mut P,
        kids: &[usize],
        range: std::ops::Range<usize>,
        alpha: f32,
        depth: usize,
    ) {
        let groups = &self.prepared.groups;
        let collapse = self.options.collapse_below_px;
        // Own-fill comparison images draw every member's own stand-in instead.
        let merge = collapse > 0.0 && self.options.stand_in == StandIn::Coverage;
        for g in range {
            self.stats.visited += 1;
            self.stats.groups += 1;
            if let Some(view) = self.options.viewport {
                if !groups.visible(g, self.camera, view) {
                    self.stats.culled += 1;
                    continue;
                }
            }
            if merge
                && depth < MAX_DEPTH
                && f64::from(groups.longest(g)) * self.options.lod_scale < collapse
            {
                self.stats.collapsed += 1;
                groups.draw(p, g, alpha);
                continue;
            }
            let span = groups.span(g);
            if span.leaf {
                for &k in &kids[span.range()] {
                    self.draw(p, k, alpha, depth + 1);
                }
            } else {
                self.groups(p, kids, span.range(), alpha, depth);
            }
        }
    }

    /// Whether node `i` (cached solid fill `fill`) paints two or more units that can
    /// overlap. Stops at the second visible child, so a wide parent is not scanned whole.
    fn overlaps(&self, i: usize, fill: Option<Color>) -> bool {
        let n = &self.nodes[i];
        let own = n.kind == "text" || n.kind == "image" || color::visible(&n.fill, fill);
        let units = usize::from(own)
            + usize::from(n.kind == "text" && n.lines.len() > 1)
            + usize::from(n.decoration.is_some())
            + usize::from(stroke::edges(n).is_some())
            + n.shadow.len();
        units >= 2
            || units
                + self.prepared.children[i]
                    .iter()
                    .filter(|&&c| !self.nodes[c].hidden)
                    .take(2 - units)
                    .count()
                >= 2
    }

    fn contents<P: Painter>(
        &mut self,
        p: &mut P,
        i: usize,
        c: Cached<'_>,
        alpha: f32,
        depth: usize,
    ) {
        let (nodes, prepared) = (self.nodes, self.prepared);
        let n = &nodes[i];
        self.stats.layers += shadow::paint(p, n, c, alpha, false, self.options.shadows);
        if n.kind != "text" {
            let b = geometry::rect(&n.bounds);
            if let Some((paint, at)) = color::fill(&n.fill, c.fill, c.stops, b, alpha) {
                p.set_paint(paint);
                p.set_paint_transform(at);
                p.fill_path(c.path());
                p.reset_paint_transform();
            }
        }
        match n.kind.as_str() {
            "text" => {
                let res = &mut *self.resources;
                match n.font_id.as_ref().and_then(|f| res.fonts.get_mut(f)) {
                    Some(font) => {
                        let (glyphs, greeked) = text_lod::draw(
                            p,
                            n,
                            c.fill,
                            font,
                            &mut res.text_cache,
                            alpha,
                            self.camera,
                            self.device_scale,
                            &self.options,
                        );
                        self.stats.glyphs += glyphs;
                        self.stats.greeked += greeked;
                    }
                    None => self.placeholder(p, n, alpha),
                }
            }
            "image" => match n
                .asset_id
                .as_ref()
                .and_then(|a| self.resources.images.get(a))
            {
                Some(image) => {
                    self.stats.layers += usize::from(draw_image(p, n, c.path(), image, alpha));
                }
                None => self.placeholder(p, n, alpha),
            },
            _ => {}
        }
        self.stats.layers += shadow::paint(p, n, c, alpha, true, self.options.shadows);
        let kids = &prepared.children[i];
        if !kids.is_empty() {
            let b = &n.bounds;
            // A clip that cannot cut anything is skipped when the caller allows it.
            let elided = n.clip && self.options.elide_clips && prepared.lod.clip_free(i);
            if !n.clip || elided {
                self.children(p, i, alpha, depth);
            } else if b.width > 0.0 && b.height > 0.0 {
                self.stats.layers += 1;
                p.push_clip_layer(c.path());
                self.children(p, i, alpha, depth);
                p.pop_layer();
            }
        }
        // Deliberately after descendants, outside this node's own clip.
        self.stats.layers += stroke::paint(p, n, c, alpha, self.device_scale);
    }

    /// "MISSING FONT/IMAGE" in a 3x5 bitmap alphabet, as the other painters draw it.
    fn placeholder<P: Painter>(&mut self, p: &mut P, n: &SceneNode, alpha: f32) {
        self.stats.placeholders += 1;
        let image = n.kind == "image";
        let b = geometry::rect(&n.bounds);
        if image {
            if let Some(c) = color::solid_color(Some(PLACEHOLDER_BACKGROUND), alpha) {
                p.set_paint(c.into());
                p.fill_rect(&b);
            }
        }
        let (label, ink) = if image {
            (MISSING_IMAGE, MISSING_IMAGE_INK)
        } else {
            (MISSING_FONT, MISSING_FONT_INK)
        };
        let Some(c) = color::solid_color(Some(ink), alpha) else {
            return;
        };
        p.set_paint(c.into());
        for (i, ch) in label.chars().enumerate() {
            for (y, row) in bits(ch).iter().enumerate() {
                for x in 0..3 {
                    if row & (1 << (2 - x)) != 0 {
                        let x0 = b.x0 + 4.0 + i as f64 * 8.0 + f64::from(x) * 2.0;
                        let y0 = b.y0 + 4.0 + y as f64 * 2.0;
                        p.fill_rect(&Rect::new(x0, y0, x0 + 2.0, y0 + 2.0));
                    }
                }
            }
        }
    }
}

const MISSING_IMAGE: &str = "MISSING IMAGE";
const MISSING_FONT: &str = "MISSING FONT";

/// Scene-px box of the placeholder label a text or image node draws when its font or
/// image is missing (2 px cells, 8 px per character, from 4 px inside the top left).
pub(crate) fn placeholder_box(n: &SceneNode) -> Option<Rect> {
    let label = match n.kind.as_str() {
        "image" => MISSING_IMAGE,
        "text" => MISSING_FONT,
        _ => return None,
    };
    let b = geometry::rect(&n.bounds);
    let chars = label.chars().count() as f64;
    Some(Rect::new(
        b.x0 + 4.0,
        b.y0 + 4.0,
        b.x0 + 8.0 * chars + 2.0,
        b.y0 + 14.0,
    ))
}

fn bits(c: char) -> [u8; 5] {
    match c {
        'M' => [5, 7, 7, 5, 5],
        'I' => [7, 2, 2, 2, 7],
        'S' => [7, 4, 7, 1, 7],
        'N' => [5, 7, 7, 7, 5],
        'G' => [7, 4, 5, 5, 7],
        'F' => [7, 4, 6, 4, 4],
        'O' => [7, 5, 5, 5, 7],
        'T' => [7, 2, 2, 2, 2],
        'A' => [2, 5, 7, 5, 5],
        'E' => [7, 4, 6, 4, 7],
        _ => [0; 5],
    }
}

/// `fit`/`fill` stretch, `contain` letterboxes, `cover` crops; always centered and
/// clipped to the node's rounded box. `crop` selects a normalized source rect first.
/// Returns whether it drew (and so pushed its clip layer).
fn draw_image<P: Painter>(
    p: &mut P,
    n: &SceneNode,
    path: &BezPath,
    image: &Image,
    alpha: f32,
) -> bool {
    let b = geometry::rect(&n.bounds);
    let [cx, cy, cw, ch] = n
        .crop
        .as_ref()
        .map_or([0.0, 0.0, 1.0, 1.0], |c| [c.x, c.y, c.width, c.height])
        .map(f64::from);
    let (iw, ih) = (f64::from(image.width), f64::from(image.height));
    let (sw, sh) = (iw * cw, ih * ch);
    if sw <= 0.0 || sh <= 0.0 || b.width() <= 0.0 || b.height() <= 0.0 {
        return false;
    }
    let (w, h) = match n.fit.as_str() {
        "cover" | "contain" => {
            let (fx, fy) = (b.width() / sw, b.height() / sh);
            let r = if n.fit == "cover" {
                fx.max(fy)
            } else {
                fx.min(fy)
            };
            (sw * r, sh * r)
        }
        _ => (b.width(), b.height()),
    };
    let x = b.x0 + (b.width() - w) / 2.0;
    let y = b.y0 + (b.height() - h) / 2.0;
    let brush = paint::Image {
        image: image.source.clone(),
        sampler: ImageSampler {
            x_extend: Extend::Pad,
            y_extend: Extend::Pad,
            quality: ImageQuality::Medium,
            alpha,
        },
    };
    p.push_clip_layer(path);
    p.set_paint(PaintType::Image(brush));
    p.set_paint_transform(
        Affine::translate((x, y))
            * Affine::scale_non_uniform(w / sw, h / sh)
            * Affine::translate((-iw * cx, -ih * cy)),
    );
    p.fill_rect(&Rect::new(x, y, x + w, y + h));
    p.reset_paint_transform();
    p.pop_layer();
    true
}
