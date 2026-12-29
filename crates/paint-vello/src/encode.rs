//! scene-3 → Vello drawing calls, in the Canvas2D painter's order: outer shadows,
//! fill, text/image/vector, inset shadows, children (clipped when `clip`), then stroke.
use crate::color;
use crate::cull::Shape;
use crate::direct::{Band, Plan, Seen};
use crate::geometry;
use crate::lod::{self, StandIn};
use crate::missing::Labels;
use crate::painter::Painter;
use crate::prepared::Cached;
pub use crate::prepared::Prepared;
use crate::resources::Resources;
use crate::shadow::{self, Shadows};
use crate::vector::Vector;
use crate::{cull, image, stroke, text};
use fagent_layout::{Asset, Font, SceneNode};
use serde::Deserialize;
use std::sync::Arc;
use vello_common::kurbo::{Affine, Rect};
use vello_common::peniko::Color;

mod cuts;
use cuts::Held;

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

#[derive(Clone, Copy, Debug, Default)]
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
    /// Use fewer layers than the scene describes, where that looks the same
    /// ([`crate::direct`]). Not byte-identical: exports, parity and the web viewer keep it off.
    pub direct: bool,
    /// Standard deviation in device px beyond which a blur is always computed: its filter would
    /// need larger layers than the renderer can have. 0 is no limit.
    pub widest_blur: f64,
    /// The labels of what is missing ("MISSING IMAGE") count for culling: they reach out of the
    /// boxes they are for, and a view that is drawn in parts needs all of them. The web viewer and
    /// exports, which keep it off, leave out those of boxes that are out of view.
    pub whole_labels: bool,
    /// Baselines are where a browser has them on a screen of the camera's scale, when that is
    /// above 1 ([`crate::text`]); up to 1 they are where the scene has them. For pictures of one
    /// scale: in a view, every text would jump by a device px now and then while it zooms. Not
    /// with `direct`, whose plan looks for texts where the scene has them.
    pub device_baselines: bool,
}

impl EncodeOptions {
    /// Whether the text `n` is drawn as bars.
    fn is_greek(&self, n: &SceneNode, device_scale: f64) -> bool {
        f64::from(n.font_size) * device_scale < self.greek_below_px
    }

    /// The scale of the screen whose baselines texts get, if not those of the scene.
    fn screen(&self, device_scale: f64) -> Option<f64> {
        (self.device_baselines && device_scale > 1.0).then_some(device_scale)
    }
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
    /// Clips that cut single parts instead of a layer (`direct`).
    pub cuts: usize,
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
    debug_assert!(!(options.direct && options.device_baselines));
    let screen = options.screen(device_scale);
    if let (Some(scale), Some(view)) = (screen, options.viewport) {
        // Extents are those of the scene: also draw a text that only its move brings into view.
        options.viewport = Some(view.inflate(0.0, text::FARTHEST * scale));
    }
    let plan = options.direct.then(|| {
        let band = Band::of(&options, device_scale);
        prepared.plans.get(nodes, prepared, resources, band)
    });
    let labels = (options.direct || options.whole_labels)
        .then(|| prepared.missing.labels(nodes, prepared, resources))
        .flatten();
    let mut e = Encoder {
        nodes,
        prepared,
        resources,
        camera,
        options,
        device_scale,
        screen,
        stats: EncodeStats::default(),
        seen: Seen::new(options.viewport, camera, device_scale),
        plan,
        labels,
        cut: Vec::new(),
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
    /// See [`EncodeOptions::screen`].
    screen: Option<f64>,
    stats: EncodeStats,
    seen: Seen,
    /// With [`EncodeOptions::direct`].
    plan: Option<Arc<Plan>>,
    /// With it or [`EncodeOptions::whole_labels`], when something is missing.
    labels: Option<Arc<Labels>>,
    /// The clipping nodes around the current one that have no layer, outermost first: their
    /// shapes cut each part on its own.
    cut: Vec<(usize, Shape)>,
}

impl Encoder<'_> {
    fn draw<P: Painter>(&mut self, p: &mut P, i: usize, alpha: f32, depth: usize) {
        self.stats.visited += 1;
        // A hidden node (`visible:false`) and its subtree are never painted.
        if depth > MAX_DEPTH || self.nodes[i].hidden {
            return;
        }
        if let Some(view) = self.options.viewport {
            let extent = match &self.labels {
                Some(labels) if self.options.whole_labels => labels.extents[i],
                _ => self.prepared.extents[i],
            };
            if !cull::visible(extent, self.camera, view) {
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
            let [x0, y0, x1, y1] = lod.rect(i).map(f64::from);
            let held = self.cut(p, i, false, |_| Rect::new(x0, y0, x1, y1));
            lod.draw(p, i, color, alpha);
            held.end(p);
            return;
        }
        self.stats.nodes += 1;
        // One cache lookup per drawn node, shared by `overlaps` and `contents`.
        let lookup = self.prepared.cached(i, n);
        let c = lookup.get();
        // Group opacity needs an isolated layer only when parts can overlap.
        if a < 1.0 && overlaps(nodes, self.prepared, i, c.fill) {
            // The clips around it cut it as one.
            let held = self.cut(p, i, true, |e| e.extent(i));
            let around = std::mem::take(&mut self.cut);
            self.stats.layers += 1;
            self.stats.opacity_layers += 1;
            p.push_opacity_layer(a);
            self.contents(p, i, c, 1.0, depth);
            p.pop_layer();
            self.cut = around;
            held.end(p);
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
                let around = match &self.labels {
                    Some(labels) if self.options.whole_labels => &labels.groups,
                    _ => groups,
                };
                if !around.visible(g, self.camera, view) {
                    self.stats.culled += 1;
                    continue;
                }
            }
            if merge
                && depth < MAX_DEPTH
                && f64::from(groups.longest(g)) * self.options.lod_scale < collapse
            {
                self.stats.collapsed += 1;
                let held = self.cut_area(p, false, groups.rect(g));
                groups.draw(p, g, alpha);
                held.end(p);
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
        if n.shadow.iter().any(|s| !s.inset) {
            self.outer_shadows(p, i, c, alpha);
        }
        // A container without a look of its own has nothing to cut here.
        let paints = matches!(n.kind.as_str(), "text" | "image" | "vector")
            || color::visible(&n.fill, c.fill)
            || n.shadow.iter().any(|s| s.inset);
        let held = match paints {
            true => self.cut_own(p, i),
            false => Held::default(),
        };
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
            "text" => match n
                .font_id
                .as_ref()
                .and_then(|f| self.resources.fonts.get_mut(f))
            {
                Some(_) if self.options.is_greek(n, self.device_scale) => {
                    let band = prepared.bands.get(i, n);
                    self.stats.greeked += text::greek(p, n, c.fill, alpha, band);
                }
                Some(font) => {
                    // One line is in view when its text is.
                    let long = n.decoration.is_some() && n.lines.len() > 1;
                    let view = self.options.viewport.filter(|_| long);
                    let drawing = text::Drawing {
                        alpha,
                        camera: self.camera,
                        screen: self.screen,
                        view: view.map(|view| self.camera.inverse().transform_rect_bbox(view)),
                    };
                    self.stats.glyphs += text::paint(p, n, c.fill, font, drawing);
                }
                None => self.placeholder(p, n, alpha),
            },
            "image" => match n
                .asset_id
                .as_ref()
                .and_then(|a| self.resources.images.get(a))
            {
                Some(image) => {
                    let direct = self.options.direct;
                    self.stats.layers += image::draw(p, n, c.path(), image, alpha, direct);
                }
                None => self.placeholder(p, n, alpha),
            },
            "vector" => {
                if let Some(vector) = prepared.vectors.get(i) {
                    vector.paint(p, geometry::rect(&n.bounds), alpha, self.camera);
                }
            }
            _ => {}
        }
        self.stats.layers += shadow::paint(p, n, c, alpha, true, self.shadows(i));
        held.end(p);
        if !prepared.children[i].is_empty() {
            if n.clip {
                self.clipped_children(p, i, c, alpha, depth);
            } else {
                self.children(p, i, alpha, depth);
            }
        }
        // Deliberately after descendants, outside this node's own clip.
        if n.strokes().next().is_some() {
            let held = self.cut_strokes(p, i);
            self.stats.layers += stroke::paint(p, n, c, alpha, self.device_scale);
            held.end(p);
        }
    }

    fn placeholder<P: Painter>(&mut self, p: &mut P, n: &SceneNode, alpha: f32) {
        self.stats.placeholders += 1;
        image::placeholder(p, n, alpha);
    }
}

/// Whether node `i` (cached solid fill `fill`) paints two or more units that can overlap. Stops
/// at the second visible child, so a wide parent is not scanned whole.
pub(crate) fn overlaps(
    nodes: &[SceneNode],
    prepared: &Prepared,
    i: usize,
    fill: Option<Color>,
) -> bool {
    let n = &nodes[i];
    let own = n.kind == "text" || n.kind == "image" || color::visible(&n.fill, fill);
    let units = usize::from(own)
        + prepared.vectors.get(i).map_or(0, Vector::count)
        + usize::from(n.kind == "text" && n.lines.len() > 1)
        + usize::from(n.decoration.is_some())
        // Letters meet where a path turns under them.
        + usize::from(n.text_path.is_some())
        + stroke::painted(n)
        + n.shadow.len();
    units >= 2
        || units
            + prepared.children[i]
                .iter()
                .filter(|&&c| !nodes[c].hidden)
                .take(2 - units)
                .count()
            >= 2
}
